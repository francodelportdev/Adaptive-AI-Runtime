use std::fs;
use std::io;
use std::path::Path;

// Missing files mean "not exposed by this kernel/driver", not an error
pub fn read_trimmed(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(Some(content.trim().to_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn parse_u64(value: &str) -> Option<u64> {
    value.trim().parse().ok()
}

// PCI IDs in sysfs look like "0x10de"
pub fn parse_hex_u16(value: &str) -> Option<u16> {
    let value = value.trim();
    let digits = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    u16::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_decimal_values() {
        assert_eq!(parse_u64("8589934592\n"), Some(8_589_934_592));
        assert_eq!(parse_u64(""), None);
        assert_eq!(parse_u64("abc"), None);
    }

    #[test]
    fn parses_pci_hex_ids() {
        assert_eq!(parse_hex_u16("0x10de\n"), Some(0x10de));
        assert_eq!(parse_hex_u16("1002"), Some(0x1002));
        assert_eq!(parse_hex_u16("0xzz"), None);
    }
}
