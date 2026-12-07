use std::io::{Cursor, Read};

use guard::Limits;

use crate::ExtractError;

/// A ZIP archive that refuses to inflate more than the configured limits.
pub struct Zip<'a> {
    archive: zip::ZipArchive<Cursor<&'a [u8]>>,
    inflated: u64,
    limits: Limits,
}

impl<'a> Zip<'a> {
    pub fn open(bytes: &'a [u8], limits: &Limits) -> Result<Self, ExtractError> {
        let archive = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| ExtractError::Container(e.to_string()))?;
        Ok(Zip {
            archive,
            inflated: 0,
            limits: *limits,
        })
    }

    pub fn names(&self) -> Vec<String> {
        self.archive.file_names().map(str::to_owned).collect()
    }

    /// Reads one entry. `Ok(None)` means the entry does not exist.
    pub fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, ExtractError> {
        let entry = match self.archive.by_name(name) {
            Ok(e) => e,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(e) => return Err(ExtractError::Container(e.to_string())),
        };
        let budget = self
            .limits
            .max_part_bytes
            .min(self.limits.max_total_bytes.saturating_sub(self.inflated));
        let mut out = Vec::new();
        // Read one byte past the budget so an oversized entry is detectable.
        let read = entry.take(budget.saturating_add(1)).read_to_end(&mut out);
        self.inflated = self.inflated.saturating_add(out.len() as u64);
        if out.len() as u64 > budget {
            return Err(ExtractError::TooLarge);
        }
        match read {
            Ok(_) => Ok(Some(out)),
            // A corrupt deflate stream still yields the bytes before the damage.
            Err(_) if !out.is_empty() => Ok(Some(out)),
            Err(e) => Err(ExtractError::Container(e.to_string())),
        }
    }
}

/// Entries like `ppt/slides/slide12.xml`, sorted by their number.
pub fn numbered(names: &[String], prefix: &str, suffix: &str) -> Vec<(usize, String)> {
    let mut found: Vec<(usize, String)> = names
        .iter()
        .filter_map(|n| {
            let num = n.strip_prefix(prefix)?.strip_suffix(suffix)?;
            Some((num.parse().ok()?, n.clone()))
        })
        .collect();
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_numerically() {
        let names = vec![
            "ppt/slides/slide10.xml".to_owned(),
            "ppt/slides/slide2.xml".to_owned(),
            "ppt/slides/_rels/slide2.xml.rels".to_owned(),
        ];
        let got = numbered(&names, "ppt/slides/slide", ".xml");
        assert_eq!(got.iter().map(|(n, _)| *n).collect::<Vec<_>>(), vec![2, 10]);
    }
}
