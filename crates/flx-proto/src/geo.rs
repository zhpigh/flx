use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::net::IpAddr;

const FLXGEO_MAGIC: &[u8; 4] = b"FLXG";
const FLXGEO_VERSION: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ipv4Range {
    start: u32,
    end: u32,
    tag_id: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ipv6Range {
    start: u128,
    end: u128,
    tag_id: u16,
}

#[derive(Debug, Default, Clone)]
struct TrieNode {
    tag_id: Option<u16>,
    children: BTreeMap<String, TrieNode>,
}

/// Compact compiled binary GeoIP + Domain rule database (`.flxgeo`, zero 37MB MMDB bloat).
///
/// Lookup complexity:
/// - IPv4 / IPv6: `O(log N)` binary search over sorted non-overlapping ranges.
/// - Domain suffix: `O(labels)` reverse-label prefix trie traversal.
#[derive(Debug, Clone)]
pub struct CompactGeoDb {
    tags: Vec<String>,
    v4_ranges: Vec<Ipv4Range>,
    v6_ranges: Vec<Ipv6Range>,
    domain_entries: Vec<(String, u16)>,
    domain_trie: TrieNode,
}

impl CompactGeoDb {
    pub fn builder() -> CompactGeoBuilder {
        CompactGeoBuilder::default()
    }

    /// Look up the GeoIP tag for an IPv4 or IPv6 address in `O(log N)`.
    pub fn lookup_ip(&self, ip: IpAddr) -> Option<&str> {
        match ip {
            IpAddr::V4(v4) => {
                let target = u32::from(v4);
                let idx = self.v4_ranges.partition_point(|r| r.end < target);
                self.v4_ranges
                    .get(idx)
                    .filter(|r| target >= r.start && target <= r.end)
                    .and_then(|r| self.tags.get(r.tag_id as usize))
                    .map(String::as_str)
            }
            IpAddr::V6(v6) => {
                let target = u128::from(v6);
                let idx = self.v6_ranges.partition_point(|r| r.end < target);
                self.v6_ranges
                    .get(idx)
                    .filter(|r| target >= r.start && target <= r.end)
                    .and_then(|r| self.tags.get(r.tag_id as usize))
                    .map(String::as_str)
            }
        }
    }

    /// Look up the most specific matching domain suffix tag in `O(labels)`.
    pub fn lookup_domain(&self, domain: &str) -> Option<&str> {
        let mut node = &self.domain_trie;
        let mut matched = node.tag_id;
        for label in domain.trim().trim_matches('.').rsplit('.') {
            if label.is_empty() {
                continue;
            }
            let lower = label.to_ascii_lowercase();
            match node.children.get(&lower) {
                Some(next) => {
                    node = next;
                    if node.tag_id.is_some() {
                        matched = node.tag_id;
                    }
                }
                None => break,
            }
        }
        matched
            .and_then(|id| self.tags.get(id as usize))
            .map(String::as_str)
    }

    /// Serialize into compact `.flxgeo` binary wire format.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1024);
        out.extend_from_slice(FLXGEO_MAGIC);
        out.push(FLXGEO_VERSION);

        out.extend_from_slice(&(self.tags.len() as u16).to_be_bytes());
        for tag in &self.tags {
            let b = tag.as_bytes();
            out.push(b.len() as u8);
            out.extend_from_slice(b);
        }

        out.extend_from_slice(&(self.v4_ranges.len() as u32).to_be_bytes());
        for r in &self.v4_ranges {
            out.extend_from_slice(&r.start.to_be_bytes());
            out.extend_from_slice(&r.end.to_be_bytes());
            out.extend_from_slice(&r.tag_id.to_be_bytes());
        }

        out.extend_from_slice(&(self.v6_ranges.len() as u32).to_be_bytes());
        for r in &self.v6_ranges {
            out.extend_from_slice(&r.start.to_be_bytes());
            out.extend_from_slice(&r.end.to_be_bytes());
            out.extend_from_slice(&r.tag_id.to_be_bytes());
        }

        out.extend_from_slice(&(self.domain_entries.len() as u32).to_be_bytes());
        for (domain, tag_id) in &self.domain_entries {
            let b = domain.as_bytes();
            out.push(b.len() as u8);
            out.extend_from_slice(b);
            out.extend_from_slice(&tag_id.to_be_bytes());
        }
        out
    }

    /// Deserialize from compact `.flxgeo` binary bytes.
    pub fn from_bytes(buf: &[u8]) -> Result<Self, Error> {
        let mut pos = 0usize;
        if buf.len() < 5 || &buf[..4] != FLXGEO_MAGIC || buf[4] != FLXGEO_VERSION {
            return Err(Error::new(ErrorKind::InvalidData, "invalid .flxgeo header"));
        }
        pos += 5;

        let tag_count = checked_table_count(read_u16(buf, &mut pos)? as usize, 1, buf.len() - pos)?;
        let mut tags = Vec::with_capacity(tag_count);
        for _ in 0..tag_count {
            let len = read_u8(buf, &mut pos)? as usize;
            let bytes = read_slice(buf, &mut pos, len)?;
            let tag = String::from_utf8(bytes.to_vec())
                .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid tag utf8"))?;
            tags.push(tag);
        }

        let v4_count = checked_table_count(read_u32(buf, &mut pos)? as usize, 10, buf.len() - pos)?;
        let mut v4_ranges = Vec::with_capacity(v4_count);
        for _ in 0..v4_count {
            let start = read_u32(buf, &mut pos)?;
            let end = read_u32(buf, &mut pos)?;
            let tag_id = read_u16(buf, &mut pos)?;
            v4_ranges.push(Ipv4Range { start, end, tag_id });
        }

        let v6_count = checked_table_count(read_u32(buf, &mut pos)? as usize, 34, buf.len() - pos)?;
        let mut v6_ranges = Vec::with_capacity(v6_count);
        for _ in 0..v6_count {
            let start = read_u128(buf, &mut pos)?;
            let end = read_u128(buf, &mut pos)?;
            let tag_id = read_u16(buf, &mut pos)?;
            v6_ranges.push(Ipv6Range { start, end, tag_id });
        }

        let dom_count = checked_table_count(read_u32(buf, &mut pos)? as usize, 3, buf.len() - pos)?;
        let mut domain_entries = Vec::with_capacity(dom_count);
        let mut domain_trie = TrieNode::default();
        for _ in 0..dom_count {
            let len = read_u8(buf, &mut pos)? as usize;
            let bytes = read_slice(buf, &mut pos, len)?;
            let dom = String::from_utf8(bytes.to_vec())
                .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid domain utf8"))?;
            let tag_id = read_u16(buf, &mut pos)?;
            insert_trie(&mut domain_trie, &dom, tag_id);
            domain_entries.push((dom, tag_id));
        }

        Ok(Self {
            tags,
            v4_ranges,
            v6_ranges,
            domain_entries,
            domain_trie,
        })
    }

    /// Build a realistic compact starter rule/GeoIP database (CN/US/JP/SG/EU/PRIVATE) well under 200 KB.
    pub fn builtin_compact_bundle() -> Self {
        let mut b = Self::builder();
        for (cidr, tag) in [
            ("10.0.0.0/8", "PRIVATE"),
            ("127.0.0.0/8", "PRIVATE"),
            ("172.16.0.0/12", "PRIVATE"),
            ("192.168.0.0/16", "PRIVATE"),
            ("1.1.1.0/24", "US"),
            ("8.8.8.0/24", "US"),
            ("104.16.0.0/12", "US"),
            ("114.114.114.0/24", "CN"),
            ("223.5.5.0/24", "CN"),
            ("119.29.29.0/24", "CN"),
            ("202.96.0.0/16", "CN"),
            ("133.0.0.0/8", "JP"),
            ("103.21.244.0/22", "SG"),
            ("185.0.0.0/8", "EU"),
            ("2400:3200::/32", "CN"),
            ("2606:4700::/32", "US"),
        ] {
            let _ = b.add_cidr(cidr, tag);
        }
        for (dom, tag) in [
            ("cn", "CN"),
            ("qq.com", "CN"),
            ("baidu.com", "CN"),
            ("aliyun.com", "CN"),
            ("bilibili.com", "CN"),
            ("github.com", "GLOBAL"),
            ("google.com", "GLOBAL"),
            ("openai.com", "AI"),
            ("anthropic.com", "AI"),
            ("googleapis.com", "AI"),
        ] {
            b.add_domain_suffix(dom, tag);
        }
        b.build()
    }
}

/// Builder for compiling sorted CIDR tables and reverse-label suffix tries into `CompactGeoDb`.
#[derive(Debug, Default)]
pub struct CompactGeoBuilder {
    tag_index: BTreeMap<String, u16>,
    tags: Vec<String>,
    v4_ranges: Vec<Ipv4Range>,
    v6_ranges: Vec<Ipv6Range>,
    domain_entries: Vec<(String, u16)>,
}

impl CompactGeoBuilder {
    fn intern_tag(&mut self, tag: &str) -> u16 {
        if let Some(&id) = self.tag_index.get(tag) {
            return id;
        }
        let id = self.tags.len() as u16;
        self.tags.push(tag.to_string());
        self.tag_index.insert(tag.to_string(), id);
        id
    }

    pub fn add_cidr(&mut self, cidr: &str, tag: &str) -> Result<(), Error> {
        let (ip_str, prefix_str) = cidr
            .split_once('/')
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "missing /prefix in CIDR"))?;
        let prefix: u32 = prefix_str
            .parse()
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid CIDR prefix"))?;
        let tag_id = self.intern_tag(tag);
        match ip_str
            .parse::<IpAddr>()
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid IP in CIDR"))?
        {
            IpAddr::V4(v4) => {
                if prefix > 32 {
                    return Err(Error::new(ErrorKind::InvalidInput, "IPv4 prefix > 32"));
                }
                let mask = if prefix == 0 {
                    0
                } else {
                    !0u32 << (32 - prefix)
                };
                let start = u32::from(v4) & mask;
                let end = start | !mask;
                self.v4_ranges.push(Ipv4Range { start, end, tag_id });
            }
            IpAddr::V6(v6) => {
                if prefix > 128 {
                    return Err(Error::new(ErrorKind::InvalidInput, "IPv6 prefix > 128"));
                }
                let mask = if prefix == 0 {
                    0
                } else {
                    !0u128 << (128 - prefix)
                };
                let start = u128::from(v6) & mask;
                let end = start | !mask;
                self.v6_ranges.push(Ipv6Range { start, end, tag_id });
            }
        }
        Ok(())
    }

    pub fn add_domain_suffix(&mut self, suffix: &str, tag: &str) {
        let norm = suffix.trim().trim_matches('.').to_ascii_lowercase();
        if norm.is_empty() {
            return;
        }
        let tag_id = self.intern_tag(tag);
        self.domain_entries.push((norm, tag_id));
    }

    pub fn build(mut self) -> CompactGeoDb {
        flx_core::compact_sort_by_key(&mut self.v4_ranges, |r| (r.start, r.end));
        flx_core::compact_sort_by_key(&mut self.v6_ranges, |r| (r.start, r.end));
        flx_core::compact_sort(&mut self.domain_entries);
        self.domain_entries.dedup();
        let mut domain_trie = TrieNode::default();
        for (dom, tag_id) in &self.domain_entries {
            insert_trie(&mut domain_trie, dom, *tag_id);
        }
        CompactGeoDb {
            tags: self.tags,
            v4_ranges: self.v4_ranges,
            v6_ranges: self.v6_ranges,
            domain_entries: self.domain_entries,
            domain_trie,
        }
    }
}

fn insert_trie(root: &mut TrieNode, domain: &str, tag_id: u16) {
    let mut node = root;
    for label in domain.rsplit('.') {
        if !label.is_empty() {
            node = node.children.entry(label.to_string()).or_default();
        }
    }
    node.tag_id = Some(tag_id);
}

fn checked_table_count(
    count: usize,
    min_entry_bytes: usize,
    remaining: usize,
) -> Result<usize, Error> {
    let needed = count
        .checked_mul(min_entry_bytes)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, ".flxgeo table count overflow"))?;
    if needed > remaining {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!(".flxgeo declared count {count} exceeds remaining {remaining} bytes"),
        ));
    }
    Ok(count)
}

fn read_u8(buf: &[u8], pos: &mut usize) -> Result<u8, Error> {
    let b = *buf
        .get(*pos)
        .ok_or_else(|| Error::new(ErrorKind::UnexpectedEof, "eof u8"))?;
    *pos += 1;
    Ok(b)
}

fn read_u16(buf: &[u8], pos: &mut usize) -> Result<u16, Error> {
    let s = read_slice(buf, pos, 2)?;
    Ok(u16::from_be_bytes([s[0], s[1]]))
}

fn read_u32(buf: &[u8], pos: &mut usize) -> Result<u32, Error> {
    let s = read_slice(buf, pos, 4)?;
    Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u128(buf: &[u8], pos: &mut usize) -> Result<u128, Error> {
    let s = read_slice(buf, pos, 16)?;
    Ok(u128::from_be_bytes(s.try_into().unwrap()))
}

fn read_slice<'a>(buf: &'a [u8], pos: &mut usize, len: usize) -> Result<&'a [u8], Error> {
    let end = pos.saturating_add(len);
    let slice = buf
        .get(*pos..end)
        .ok_or_else(|| Error::new(ErrorKind::UnexpectedEof, "eof slice"))?;
    *pos = end;
    Ok(slice)
}
