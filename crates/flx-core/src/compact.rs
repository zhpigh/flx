//! Compact type-erased runtime helpers to eliminate generic monomorphization bloat
//! (zero `unsafe`, 100% lossless behavior).

use std::cmp::Ordering;
use std::future::Future;
use std::pin::Pin;

use tokio::task::JoinHandle;

trait CompactSortable {
    fn len(&self) -> usize;
    fn cmp_idx(&mut self, a: usize, b: usize) -> Ordering;
    fn swap_idx(&mut self, a: usize, b: usize);
}

struct SliceSorter<'a, T, F> {
    slice: &'a mut [T],
    cmp: F,
}

impl<T, F: FnMut(&T, &T) -> Ordering> CompactSortable for SliceSorter<'_, T, F> {
    fn len(&self) -> usize {
        self.slice.len()
    }

    fn cmp_idx(&mut self, a: usize, b: usize) -> Ordering {
        (self.cmp)(&self.slice[a], &self.slice[b])
    }

    fn swap_idx(&mut self, a: usize, b: usize) {
        self.slice.swap(a, b);
    }
}

fn insertion_sort(s: &mut dyn CompactSortable, lo: usize, hi: usize) {
    let mut i = lo + 1;
    while i < hi {
        let mut j = i;
        while j > lo && s.cmp_idx(j - 1, j) == Ordering::Greater {
            s.swap_idx(j - 1, j);
            j -= 1;
        }
        i += 1;
    }
}

fn reverse(s: &mut dyn CompactSortable, mut a: usize, mut b: usize) {
    while a + 1 < b {
        b -= 1;
        s.swap_idx(a, b);
        a += 1;
    }
}

fn rotate(s: &mut dyn CompactSortable, lo: usize, mid: usize, hi: usize) {
    if lo == mid || mid == hi {
        return;
    }
    reverse(s, lo, mid);
    reverse(s, mid, hi);
    reverse(s, lo, hi);
}

fn merge_in_place(s: &mut dyn CompactSortable, lo: usize, mid: usize, hi: usize) {
    if lo >= mid || mid >= hi || s.cmp_idx(mid - 1, mid) != Ordering::Greater {
        return;
    }
    let left_len = mid - lo;
    let right_len = hi - mid;
    if left_len + right_len <= 16 {
        insertion_sort(s, lo, hi);
        return;
    }
    let (l_split, r_split) = if left_len >= right_len {
        let l_mid = lo + left_len / 2;
        let mut a = mid;
        let mut b = hi;
        while a < b {
            let m = a + (b - a) / 2;
            if s.cmp_idx(m, l_mid) == Ordering::Less {
                a = m + 1;
            } else {
                b = m;
            }
        }
        (l_mid, a)
    } else {
        let r_mid = mid + right_len / 2;
        let mut a = lo;
        let mut b = mid;
        while a < b {
            let m = a + (b - a) / 2;
            if s.cmp_idx(m, r_mid) != Ordering::Greater {
                a = m + 1;
            } else {
                b = m;
            }
        }
        (a, r_mid)
    };
    rotate(s, l_split, mid, r_split);
    let new_mid = l_split + (r_split - mid);
    merge_in_place(s, lo, l_split, new_mid);
    merge_in_place(s, new_mid, r_split, hi);
}

#[inline(never)]
fn sort_dyn(s: &mut dyn CompactSortable) {
    let len = s.len();
    if len <= 1 {
        return;
    }
    const RUN: usize = 16;
    let mut start = 0;
    while start < len {
        let end = (start + RUN).min(len);
        insertion_sort(s, start, end);
        start = end;
    }
    let mut width = RUN;
    while width < len {
        let mut lo = 0;
        while lo + width < len {
            let mid = lo + width;
            let hi = (mid + width).min(len);
            merge_in_place(s, lo, mid, hi);
            lo = hi;
        }
        width *= 2;
    }
}

/// Stable, zero-unsafe, zero-allocation type-erased sort using a custom comparator.
pub fn compact_sort_by<T, F>(slice: &mut [T], cmp: F)
where
    F: FnMut(&T, &T) -> Ordering,
{
    let mut sorter = SliceSorter { slice, cmp };
    sort_dyn(&mut sorter);
}

/// Stable, zero-unsafe, zero-allocation type-erased sort using `Ord`.
pub fn compact_sort<T: Ord>(slice: &mut [T]) {
    compact_sort_by(slice, T::cmp);
}

/// Stable, zero-unsafe, zero-allocation type-erased sort by key extractor.
pub fn compact_sort_by_key<T, K: Ord, F>(slice: &mut [T], mut key: F)
where
    F: FnMut(&T) -> K,
{
    compact_sort_by(slice, |a, b| key(a).cmp(&key(b)));
}

#[inline(never)]
fn spawn_erased(fut: Pin<Box<dyn Future<Output = ()> + Send + 'static>>) -> JoinHandle<()> {
    tokio::spawn(fut)
}

/// Spawn a `()` future through a single monomorphized Tokio task harness.
pub fn spawn_boxed<F>(fut: F) -> JoinHandle<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    spawn_erased(Box::pin(fut))
}

type ErasedBlockingFn = Box<dyn FnOnce() -> Box<dyn std::any::Any + Send> + Send>;

#[inline(never)]
fn spawn_blocking_erased(f: ErasedBlockingFn) -> JoinHandle<Box<dyn std::any::Any + Send>> {
    tokio::task::spawn_blocking(f)
}

/// Run a blocking closure through a single monomorphized `tokio::task::spawn_blocking` harness.
pub async fn spawn_blocking_boxed<T, F>(f: F) -> Result<T, tokio::task::JoinError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let boxed = spawn_blocking_erased(Box::new(move || {
        Box::new(f()) as Box<dyn std::any::Any + Send>
    }))
    .await?;
    Ok(*boxed
        .downcast::<T>()
        .expect("spawn_blocking_boxed type mismatch"))
}

#[inline(never)]
fn serialize_erased_vec(
    v: &dyn crate::json_compact::ErasedSerialize,
) -> serde_json::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(128);
    let mut ser = serde_json::Serializer::new(&mut buf);
    v.erase_serialize(&mut ser)?;
    Ok(buf)
}

#[inline(never)]
fn serialize_erased_string(
    v: &dyn crate::json_compact::ErasedSerialize,
) -> serde_json::Result<String> {
    let buf = serialize_erased_vec(v)?;
    String::from_utf8(buf).map_err(|e| serde::ser::Error::custom(e.to_string()))
}

/// Serialize `T: Serialize` to compact JSON bytes through a single non-generic `Serializer` path.
pub fn to_compact_json_vec<T: serde::Serialize>(v: &T) -> serde_json::Result<Vec<u8>> {
    serialize_erased_vec(v)
}

/// Serialize `T: Serialize` to a compact JSON `String` through a single non-generic `Serializer` path.
pub fn to_compact_json_string<T: serde::Serialize>(v: &T) -> serde_json::Result<String> {
    serialize_erased_string(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_sort_preserves_stability_and_order() {
        let mut items: Vec<(u32, usize)> =
            (0usize..120).map(|i| (((i * 37) % 13) as u32, i)).collect();
        let mut expected = items.clone();
        expected.sort_by_key(|x| x.0);
        compact_sort_by_key(&mut items, |x| x.0);
        assert_eq!(items, expected);
    }
}
