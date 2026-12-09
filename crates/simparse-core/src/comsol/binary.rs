use super::invalid;
use crate::Result;

pub(super) struct Cursor<'a>(pub(super) &'a [u8]);

impl<'a> Cursor<'a> {
    pub(super) fn object(&mut self, class: &str) -> Result<()> {
        for value in [0, 1, 1] {
            self.expect(value)?;
        }
        self.string()?;
        self.expect(1)?;
        if self.string()? != "obj" {
            return Err(invalid("expected an MPHBIN object"));
        }
        for value in [0, 0, 1] {
            self.expect(value)?;
        }
        let actual = self.string()?;
        if actual != class {
            return Err(invalid(format!("expected MPHBIN {class}, found {actual}")));
        }
        Ok(())
    }

    pub(super) fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (part, rest) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| invalid("truncated MPHBIN data"))?;
        self.0 = rest;
        Ok(part)
    }

    pub(super) fn u32(&mut self) -> Result<usize> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize)
    }

    pub(super) fn expect(&mut self, expected: usize) -> Result<()> {
        let actual = self.u32()?;
        if actual != expected {
            return Err(invalid(format!(
                "unsupported MPHBIN layout: expected {expected}, found {actual}"
            )));
        }
        Ok(())
    }

    pub(super) fn string(&mut self) -> Result<String> {
        let len = self.u32()?;
        if len > 1024 {
            return Err(invalid("invalid MPHBIN string length"));
        }
        self.take(len * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| {
                char::from_u32(u32::from_le_bytes(*bytes)).ok_or_else(|| invalid("invalid UTF-32"))
            })
            .collect()
    }

    pub(super) fn words(&mut self, n: usize, stride: usize) -> Result<&'a [u8]> {
        self.take(
            n.checked_mul(stride)
                .ok_or_else(|| invalid("mesh count overflow"))?,
        )
    }
}
