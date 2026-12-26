//! Handing the tokens of `zettel-text` to Tantivy.
//!
//! Tantivy wants a text and a tokenizer. The text here is the list of tokens, and the tokenizer only takes
//! it apart. Tantivy has a type for texts that are split already, but writes each one down as JSON on the
//! way, which takes ten times the memory.

use tantivy::tokenizer::{TextAnalyzer, Token, TokenStream, Tokenizer, TokenizerManager};
use zettel_text::PageToken;

/// What the tokenizer is called in the schema. Tantivy wants one of this name for every field, also for
/// those that have no text.
pub(crate) const NAME: &str = "default";

/// Begins a token. No word contains a control character.
const TOKEN: char = '\u{2}';
/// Follows it once for each position since the token before.
const STEP: char = '\u{1}';

pub(crate) fn tokenizers() -> TokenizerManager {
    let tokenizers = TokenizerManager::new();
    tokenizers.register(NAME, TextAnalyzer::from(Decoder));
    tokenizers
}

/// Writes tokens down. They have to come in the order of their positions.
#[derive(Debug, Default)]
pub(crate) struct Encoder {
    text: String,
    position: u32,
}

impl Encoder {
    pub(crate) fn add(&mut self, token: &PageToken) {
        self.text.push(TOKEN);
        for _ in self.position..token.position {
            self.text.push(STEP);
        }
        self.position = token.position;
        self.text.push_str(&token.lexeme);
    }

    /// Adds a token whose position does not matter.
    pub(crate) fn add_anywhere(&mut self, token: &str) {
        self.text.push(TOKEN);
        self.text.push_str(token);
    }

    pub(crate) fn text(self) -> String {
        self.text
    }
}

#[derive(Debug, Clone, Copy)]
struct Decoder;

#[derive(Debug)]
struct Decoded<'a> {
    tokens: std::str::Split<'a, char>,
    token: Token,
}

impl Tokenizer for Decoder {
    type TokenStream<'a> = Decoded<'a>;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Decoded<'a> {
        let mut tokens = text.split(TOKEN);
        // There is nothing before the first one.
        let _ = tokens.next();
        Decoded {
            tokens,
            token: Token {
                position: 0,
                ..Token::default()
            },
        }
    }
}

impl TokenStream for Decoded<'_> {
    fn advance(&mut self) -> bool {
        let Some(encoded) = self.tokens.next() else {
            return false;
        };
        let lexeme = encoded.trim_start_matches(STEP);
        self.token.position += encoded.len() - lexeme.len();
        self.token.text.clear();
        self.token.text.push_str(lexeme);
        true
    }

    fn token(&self) -> &Token {
        &self.token
    }

    fn token_mut(&mut self) -> &mut Token {
        &mut self.token
    }
}

#[cfg(test)]
mod tests {
    use zettel_text::page_tokens;

    use super::*;

    #[test]
    fn tokens_arrive_as_they_were() {
        let tokens = page_tokens("Running a Wi-Fi", ["東京 getUserName", " "], []);
        let mut encoder = Encoder::default();
        tokens.iter().for_each(|token| encoder.add(token));
        let text = encoder.text();
        let mut decoder = Decoder;
        let mut stream = decoder.token_stream(&text);
        let mut arrived = Vec::new();
        while stream.advance() {
            arrived.push((stream.token().text.clone(), stream.token().position));
        }
        let sent = tokens.into_iter().map(|token| {
            let position = usize::try_from(token.position).unwrap();
            (token.lexeme, position)
        });
        assert_eq!(arrived, sent.collect::<Vec<_>>());
        assert!(!Decoder.token_stream("").advance());
    }
}
