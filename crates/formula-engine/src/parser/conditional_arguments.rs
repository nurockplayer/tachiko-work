use tachiko_semantic_core::MAX_CONDITIONAL_CRITERIA;

use super::{FormulaParseError, Parser, UnboundExpression, conditional};

impl Parser<'_> {
    pub(super) fn parse_plural_conditional_arguments(
        &mut self,
        name: &str,
        counting: bool,
    ) -> Result<UnboundExpression, FormulaParseError> {
        let values = if counting {
            None
        } else {
            let values = self.parse_column_argument()?;
            self.skip_whitespace();
            self.expect(b',', "expected ',' after the value column")?;
            Some(values)
        };
        let mut criteria = Vec::new();
        loop {
            if criteria.len() == MAX_CONDITIONAL_CRITERIA {
                return Err(self.error(format!(
                    "a conditional aggregate admits at most {MAX_CONDITIONAL_CRITERIA} criteria"
                )));
            }
            criteria.push(self.parse_column_criterion()?);
            self.skip_whitespace();
            if self.peek() != Some(b',') {
                break;
            }
            self.position += 1;
        }
        self.expect(b')', "expected ')' after function arguments")?;
        Ok(conditional(name, values, criteria))
    }
}
