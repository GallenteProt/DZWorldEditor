pub fn check(v: &str, n: u64) -> bool {
    let Some((a, b)) = v.trim().split_once('-') else { return false };
    let Ok(c) = a.parse::<u64>() else { return false };
    if c <= n || a != c.to_string() || b.len() != 40 { return false; }
    sha1_smol::Sha1::from(a.as_bytes()).digest().to_string().eq_ignore_ascii_case(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries() {
        let a = "2000000000";
        let b = sha1_smol::Sha1::from(a.as_bytes()).digest().to_string();
        let v = format!("{a}-{b}");
        assert!(check(&v, 1999999999));
        assert!(!check(&v, 2000000000));
        assert!(!check(&v, 2000000001));
        assert!(!check(&format!("2000000001-{b}"), 1999999999));
        assert!(!check("invalid", 0));
        assert!(!check(&format!("02000000000-{b}"), 0));
    }
}
