//! A conversation over the Messages API.

use anthropic::types::beta::messages::{
    BetaCacheControl, BetaContentBlock, BetaContentBlockParam, BetaMessage, BetaMessageParam,
    BetaStopReason, BetaTextBlockParam, BetaTool, BetaToolChoice, BetaToolInputSchema,
    BetaToolResultBlockParam, BetaToolUseBlockParam, MessageCreateParams,
};
use tokio::time::timeout;

use super::Claude;
use crate::chat::{Call, CallResult, Calls, Chat, End, Heard, Native, Round, Said, Used, Went};
use crate::chat::{Tool, count};
use crate::endpoint::SILENCE;
use crate::{Broken, Trouble};

/// A message as it goes back, with its thinking.
pub(crate) type Written = BetaMessageParam;

impl Claude {
    /// `hear` gets each piece of the text as it comes.
    pub(crate) async fn chat(
        &self,
        chat: &Chat<'_>,
        hear: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Heard, Broken> {
        let params = params(chat)?;
        let messages = self.client.beta().messages();
        let stream = messages.create_stream(&params).accumulate().await;
        let mut stream = stream.map_err(|error| self.broken(&error))?;
        loop {
            let event = timeout(SILENCE, stream.try_next()).await;
            let event = event.map_err(|_elapsed| Trouble::NotReached)?;
            let Some(event) = event.map_err(|error| self.broken_off(&error))? else {
                break;
            };
            if let Some(text) = event.text_delta() {
                hear(text);
            }
        }
        let message = stream.final_message().await;
        heard(message.map_err(|error| self.broken_off(&error))?)
    }
}

/// Nothing is said about how to think: which model it is decides an admin, and each has other words for that.
fn params(chat: &Chat<'_>) -> Result<MessageCreateParams, Broken> {
    let messages: Vec<BetaMessageParam> = chat.said.iter().map(message).collect();
    let params = MessageCreateParams::new(chat.model, messages, i64::from(chat.most_tokens))
        // Each call of a question repeats what the one before it had.
        .cache_control(BetaCacheControl::ephemeral());
    let params = match chat.system {
        Some(system) => params.system(system),
        None => params,
    };
    let params = chat.tools.iter().try_fold(params, |params, it| {
        Ok::<_, Broken>(params.add_tool(tool(it)?))
    })?;
    Ok(match chat.calls {
        Calls::Allowed => params,
        Calls::NotNow => params.tool_choice(BetaToolChoice::none()),
    })
}

fn tool(tool: &Tool) -> Result<BetaTool, Broken> {
    let schema = BetaToolInputSchema::try_from(tool.input.clone());
    let schema = schema.map_err(|_error| Trouble::BadAnswer)?;
    Ok(BetaTool::new(tool.name, schema).description(tool.about))
}

fn message(said: &Said<'_>) -> BetaMessageParam {
    match said {
        Said::Question(text) => BetaMessageParam::user(*text),
        Said::Answer(text) => BetaMessageParam::assistant(*text),
        Said::Round(round) => match &round.native {
            Native::Claude(written) => written.as_ref().clone(),
            Native::Compatible(_) => BetaMessageParam::assistant(blocks(round)),
        },
        Said::Results(results) => {
            let results: Vec<_> = results.iter().map(result).collect();
            BetaMessageParam::user(results)
        }
    }
}

/// A round that another kind of provider wrote.
fn blocks(round: &Round) -> Vec<BetaContentBlockParam> {
    let text = Some(&round.text).filter(|text| !text.trim().is_empty());
    let text = text.map(|text| BetaTextBlockParam::new(text.as_str()).into());
    let calls = round.calls.iter().map(|call| {
        let call = BetaToolUseBlockParam::builder()
            .id(call.id.as_str())
            .name(call.name.as_str())
            .input(call.input.clone());
        call.build().into()
    });
    text.into_iter().chain(calls).collect()
}

fn result(result: &CallResult) -> BetaContentBlockParam {
    let block = BetaToolResultBlockParam::new(result.id.as_str()).content(result.text.as_str());
    match result.went {
        Went::Well => block.into(),
        Went::Wrong => block.is_error(true).into(),
    }
}

fn heard(mut message: BetaMessage) -> Result<Heard, Broken> {
    let end = match &message.stop_reason {
        Some(BetaStopReason::EndTurn | BetaStopReason::StopSequence) => End::Done,
        Some(BetaStopReason::ToolUse) => End::Calls,
        Some(BetaStopReason::MaxTokens | BetaStopReason::ModelContextWindowExceeded) => End::CutOff,
        Some(BetaStopReason::Refusal) => End::Declined,
        // Of nothing that was asked for. A new one is no answer until somebody has thought about it.
        _ => return Err(Trouble::BadAnswer.into()),
    };
    let usage = &message.usage;
    let used = Used {
        // What it keeps of this call for the next one, it has read anew.
        input: count(usage.input_tokens)
            .saturating_add(count(usage.cache_creation_input_tokens.unwrap_or(0))),
        cached: count(usage.cache_read_input_tokens.unwrap_or(0)),
        output: count(usage.output_tokens),
    };
    let calls = message.tool_uses().map(|call| Call {
        id: call.id.clone(),
        name: call.name.clone(),
        input: call.input.clone(),
    });
    let calls = calls.collect();
    let text = message.text();
    // The provider sends such a block, and refuses to be given one.
    message
        .content
        .retain(|block| !matches!(block, BetaContentBlock::Text(text) if text.text.is_empty()));
    Ok(Heard {
        end,
        used: Some(used),
        round: Round {
            text,
            calls,
            native: Native::Claude(Box::new(message.into())),
        },
    })
}
