//! A conversation over the Messages API.

use anthropic::types::beta::messages::{
    BetaCacheControl, BetaContentBlock, BetaContentBlockDelta, BetaContentBlockParam, BetaMessage,
    BetaMessageParam, BetaMessageStreamEvent, BetaStopReason, BetaTextBlockParam, BetaTool,
    BetaToolChoice, BetaToolInputSchema, BetaToolResultBlockParam, BetaToolUseBlockParam,
    BetaUsage, MessageCreateParams,
};
use tokio::time::timeout;

use super::Claude;
use crate::chat::{Call, CallResult, Calls, Chat, End, Heard, Native, Round, Said, Used, Went};
use crate::chat::{Tool, count};
use crate::endpoint::SILENCE;
use crate::took::{BYTES_OF_A_TOKEN, Piece, lost};
use crate::{Broken, Trouble};

/// A message as it goes back, with its thinking.
pub(crate) type Written = BetaMessageParam;

impl Claude {
    pub(crate) async fn chat(
        &self,
        chat: &Chat<'_>,
        hear: &mut (dyn FnMut(Piece<'_>) + Send),
    ) -> Result<Heard, Broken> {
        let params = params(chat)?;
        let messages = self.client.beta().messages();
        let stream = messages.create_stream(&params).accumulate().await;
        let stream = stream.map_err(|error| self.broken(&error));
        let mut stream = stream.inspect_err(|broken| {
            // The SDK waits for the first event as well.
            if super::lock(&self.lost).has_agreed {
                lost(broken, hear);
            }
        })?;
        loop {
            let event = timeout(SILENCE, stream.try_next()).await;
            let event = event.map_err(|_elapsed| Trouble::NotReached.into());
            let event = event.and_then(|event| event.map_err(|error| self.broken_off(&error)));
            let Some(event) = event.inspect_err(|broken| lost(broken, hear))? else {
                break;
            };
            told(&event, hear);
        }
        let message = stream.final_message().await;
        heard(
            message.map_err(|error| self.broken_off(&error))?,
            chat.most_tokens,
        )
    }
}

/// Says what came. Thinking comes as text, or only as an estimate of its tokens where the text is kept back.
fn told(event: &BetaMessageStreamEvent, hear: &mut (dyn FnMut(Piece<'_>) + Send)) {
    use {BetaContentBlockDelta as Delta, BetaMessageStreamEvent as Event};
    if let Event::MessageStart(begun) = event {
        hear(Piece::Begun(Some(used(&begun.message.usage))));
    }
    let Event::ContentBlockDelta(came) = event else {
        return;
    };
    if let Delta::Text(more) = &came.delta {
        hear(Piece::Text(&more.text));
    } else if let Delta::Thinking(more) = &came.delta {
        let tokens = usize::try_from(more.estimated_tokens.unwrap_or(0)).unwrap_or(0);
        let estimated = tokens.saturating_mul(BYTES_OF_A_TOKEN);
        hear(Piece::Quiet(more.thinking.len().max(estimated)));
    } else if let Delta::InputJson(more) = &came.delta {
        hear(Piece::Quiet(more.partial_json.len()));
    }
}

fn used(usage: &BetaUsage) -> Used {
    Used {
        // What it keeps of this call for the next one, it has read anew.
        input: count(usage.input_tokens)
            .saturating_add(count(usage.cache_creation_input_tokens.unwrap_or(0))),
        cached: count(usage.cache_read_input_tokens.unwrap_or(0)),
        output: count(usage.output_tokens),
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
        // Without tools there is nothing to choose, and a provider refuses who says so all the same.
        Calls::NotNow if chat.tools.is_empty() => params,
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

fn heard(mut message: BetaMessage, most_tokens: u32) -> Result<Heard, Broken> {
    let end = match &message.stop_reason {
        Some(BetaStopReason::EndTurn | BetaStopReason::StopSequence) => End::Done,
        Some(BetaStopReason::ToolUse) => End::Calls,
        Some(BetaStopReason::MaxTokens | BetaStopReason::ModelContextWindowExceeded) => End::CutOff,
        Some(BetaStopReason::Refusal) => End::Declined,
        // Of nothing that was asked for. A new one is no answer until somebody has thought about it.
        _ => return Err(Trouble::BadAnswer.into()),
    };
    let used = used(&message.usage);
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
        most_tokens,
    })
}
