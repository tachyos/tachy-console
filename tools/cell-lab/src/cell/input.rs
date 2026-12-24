//! Recover one logical prompt from the shard bytes behind the live readers.
//! This is the fixture's u8 layout, independent of any external backend.
use super::{BLOCKS, PAGE, TOKENS, require};
use crate::Checked;

pub(super) fn collect<'a>(
    parts: impl IntoIterator<Item = (u32, u32, &'a [u8])>,
) -> Checked<[u8; TOKENS as usize]> {
    let mut prompt = [0; TOKENS as usize];
    let mut parts = parts.into_iter();
    for rank in 0..4 {
        for b in BLOCKS {
            let (member, block, bytes) = parts.next().ok_or("missing_page")?;
            require(
                (member, block) == (rank, b.block_no) && bytes.len() == PAGE as usize,
                "page_order",
            )?;
            for (lane, &value) in bytes[..4].iter().enumerate() {
                let position = rank + lane as u32 * 4;
                if position < b.valid_tokens.ok_or("range")? {
                    prompt[(b.start + position) as usize] = value;
                } else {
                    require(value == u8::MAX, "padding")?;
                }
            }
        }
    }
    require(parts.next().is_none(), "extra_page")?;
    Ok(prompt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{Case, accounting::Reference};

    #[test]
    fn no_page_or_position_can_be_skipped_or_substituted_by_a_constant_prompt() {
        let mut pages: Vec<_> = (0..4)
            .flat_map(|rank| {
                (0..3).map(move |block| {
                    let mut bytes = vec![0; PAGE as usize];
                    for (i, v) in bytes[..4].iter_mut().enumerate() {
                        let j = 16 * block + 4 * i as u32 + rank;
                        *v = if j < TOKENS { j as u8 } else { 255 };
                    }
                    (rank, block, bytes)
                })
            })
            .collect();
        let decode = |p: &[(u32, u32, Vec<u8>)]| {
            collect(p.iter().map(|(n, b, data)| (*n, *b, data.as_slice())))
        };
        let input = decode(&pages).unwrap();
        assert_eq!(input.as_slice(), (0..45).collect::<Vec<u8>>());
        for pos in 0..45 {
            let page = (pos % 4) * 3 + pos / 16;
            let lane = pos % 16 / 4;
            pages[page].2[lane] ^= 1;
            let changed = decode(&pages).unwrap();
            assert_ne!(input[pos], changed[pos]);
            assert!(
                Reference::before(Case::Full)
                    .unwrap()
                    .execute(&changed)
                    .is_err()
            );
            if pos == 44 {
                assert!(
                    Reference::before(Case::Ready)
                        .unwrap()
                        .execute(&changed)
                        .is_err()
                );
            }
            pages[page].2[lane] ^= 1;
        }
        assert!(decode(&pages[..11]).is_err());
        pages.swap(2, 9);
        assert!(decode(&pages).is_err());
        pages.swap(2, 9);
        pages[11].2[3] = 45;
        assert!(decode(&pages).is_err());
    }
}
