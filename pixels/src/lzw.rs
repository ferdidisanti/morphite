//! Packs the pictures of a GIF again without a change to them. A usual GIF writer empties its table each time
//! the table is full. This one keeps the full table while it fits the picture.

use rayon::prelude::*;

/// The codes of a table end here.
const FULL: usize = 4096;

/// Makes a GIF smaller. Every pixel, color and delay stays.
pub fn smaller_gif(gif: &[u8]) -> Option<Vec<u8>> {
    let table = |flags: u8| if flags & 128 != 0 { 3 << ((flags & 7) + 1) } else { 0 };
    let mut at = 13 + table(*gif.get(10)?);
    gif.starts_with(b"GIF8").then_some(())?;
    // The parts that stay, and the pictures between them: the bits of a color, the number of pixels and the data.
    let (mut kept, mut pictures) = (vec![], vec![]);
    let mut from = 0;
    let blocks = |at: &mut usize| -> Option<Vec<u8>> {
        let mut data = vec![];
        loop {
            let length = *gif.get(*at)? as usize;
            data.extend(gif.get(*at + 1..*at + 1 + length)?);
            *at += 1 + length;
            if length == 0 {
                return Some(data);
            }
        }
    };
    loop {
        match *gif.get(at)? {
            0x21 => {
                at += 2;
                blocks(&mut at)?;
            }
            0x2C => {
                let head = gif.get(at..at + 10)?;
                let side = |i: usize| u16::from_le_bytes([head[i], head[i + 1]]) as usize;
                at += 10 + table(head[9]);
                let bits = *gif.get(at)?;
                at += 1;
                kept.push(&gif[from..at]);
                let start = at;
                let data = blocks(&mut at)?;
                pictures.push((bits, side(5) * side(7), data, &gif[start..at]));
                from = at;
            }
            _ => break,
        }
    }
    let pack = |(bits, count, data, old): &(u8, usize, Vec<u8>, &[u8])| {
        let small = || {
            let pixels = read(*bits, *count, data)?;
            // How many bits the full table gets before it has to show that it still fits.
            // It rarely helps to empty the table as soon as it is full.
            let best = [4000, 0].into_iter().map(|patience| write(*bits, &pixels, patience)).find(|p| p.len() < data.len())?;
            (read(*bits, *count, &best)? == pixels).then_some(best)
        };
        match small() {
            Some(data) => {
                let mut out: Vec<u8> = data.chunks(255).flat_map(|c| std::iter::once(c.len() as u8).chain(c.iter().copied())).collect();
                out.push(0);
                out
            }
            None => old.to_vec(),
        }
    };
    let packed: Vec<Vec<u8>> = pictures.par_iter().map(pack).collect();
    let mut out = vec![];
    for (kept, packed) in kept.iter().zip(packed) {
        out.extend(*kept);
        out.extend(packed);
    }
    out.extend(&gif[from..]);
    Some(out)
}

/// The numbers of the colors of all pixels.
fn read(bits: u8, count: usize, data: &[u8]) -> Option<Vec<u8>> {
    (1..=8).contains(&bits).then_some(())?;
    let clear = 1usize << bits;
    let mut out = Vec::with_capacity(count);
    // Each code is a piece of the pixels that came before: where it starts, and its length.
    let mut table = vec![(0usize, 0usize); FULL];
    let (mut next, mut wide, mut before) = (clear + 2, bits as u32 + 1, None);
    let (mut word, mut left) = (0u32, 0);
    for byte in data {
        word |= (*byte as u32) << left;
        left += 8;
        while left >= wide {
            let code = word as usize & ((1 << wide) - 1);
            word >>= wide;
            left -= wide;
            if code == clear {
                (next, wide, before) = (clear + 2, bits as u32 + 1, None);
                continue;
            }
            if code == clear + 1 {
                return (out.len() == count).then_some(out);
            }
            let start = out.len();
            if let Some((from, length)) = before
                && next < FULL
            {
                // The code before with the first pixel of this one. That pixel is about to come.
                table[next] = (from, length + 1);
                next += 1;
            }
            if code < clear {
                out.push(code as u8);
            } else {
                (code < next).then_some(())?;
                let (from, length) = table[code];
                for i in from..from + length {
                    out.push(out[i]);
                }
            }
            (out.len() <= count).then_some(())?;
            before = Some((start, out.len() - start));
            if next == 1 << wide && wide < 12 {
                wide += 1;
            }
        }
    }
    // Some files have no end code.
    (out.len() == count).then_some(out)
}

pub fn write(bits: u8, pixels: &[u8], patience: usize) -> Vec<u8> {
    const PLACES: usize = 1 << 14;
    let clear = 1u32 << bits;
    let mut out = vec![];
    let (mut word, mut left) = (0u32, 0);
    let mut put = |code: u32, wide: u32| {
        word |= code << left;
        left += wide;
        while left >= 8 {
            out.push(word as u8);
            word >>= 8;
            left -= 8;
        }
    };
    // The code and the pixel after it, and the code for both.
    let mut table = vec![(u32::MAX, 0u32); PLACES];
    let (mut next, mut wide) = (clear as usize + 2, bits as u32 + 1);
    put(clear, wide);
    let Some((first, rest)) = pixels.split_first() else {
        put(clear + 1, wide);
        put(0, 7);
        return out;
    };
    let mut own = *first as u32;
    // Bits and pixels since the last look at a full table, and the best result of one.
    let (mut spent, mut done, mut best) = (0, 0, f32::MAX);
    for pixel in rest {
        done += 1;
        let key = own << 8 | *pixel as u32;
        let mut place = (key.wrapping_mul(0x9E3779B1) >> 18) as usize;
        while table[place].0 != key && table[place].0 != u32::MAX {
            place = (place + 1) % PLACES;
        }
        if table[place].0 == key {
            own = table[place].1;
            continue;
        }
        put(own, wide);
        spent += wide as usize;
        own = *pixel as u32;
        let mut empty = false;
        if next < FULL {
            table[place] = (key, next as u32);
            next += 1;
            if next > 1 << wide && wide < 12 {
                wide += 1;
            }
            if next == FULL {
                (spent, done, best) = (0, 0, f32::MAX);
                empty = patience == 0;
            }
        } else if spent > patience {
            let rate = spent as f32 / done as f32;
            empty = rate > best * 1.02;
            best = best.min(rate);
            (spent, done) = (0, 0);
        }
        if empty {
            put(clear, wide);
            table.fill((u32::MAX, 0));
            (next, wide) = (clear as usize + 2, bits as u32 + 1);
        }
    }
    put(own, wide);
    if next + 1 > 1 << wide && next < FULL && wide < 12 {
        wide += 1;
    }
    put(clear + 1, wide);
    // Fills the last byte.
    put(0, 7);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_comes_back() {
        let mut seed = 7u32;
        for bits in [2u8, 3, 8] {
            for count in [1usize, 2, 3, 255, 4096, 60_000, 300_000] {
                for noise in [1, 8, 100] {
                    let mut last = 0;
                    let pixels: Vec<u8> = (0..count)
                        .map(|i| {
                            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                            if (seed >> 16) % 100 < noise {
                                last = (seed >> 24) as u8;
                            }
                            (last ^ (i / 50_000) as u8) & ((1 << bits) - 1) as u8
                        })
                        .collect();
                    for patience in [0, 1500, 4000] {
                        let data = write(bits, &pixels, patience);
                        assert!(read(bits, count, &data).as_ref() == Some(&pixels), "{bits} {count} {noise} {patience}");
                    }
                }
            }
        }
    }

    #[test]
    fn another_reader_sees_the_same() {
        let mut file = vec![];
        let picture = |n: u32| (0..400 * 300u32).map(|i| ((i / 7 * n) ^ (i / 400 * 3) ^ (i.wrapping_mul(i) >> 9)) as u8 % 200).collect::<Vec<u8>>();
        let mut e = gif::Encoder::new(&mut file, 400, 300, &[9; 600]).unwrap();
        for n in 1..4 {
            e.write_frame(&gif::Frame { width: 400, height: 300, delay: n as u16, buffer: picture(n).into(), ..Default::default() }).unwrap();
        }
        drop(e);
        let small = smaller_gif(&file).unwrap();
        assert!(small.len() < file.len());
        let mut reader = gif::DecodeOptions::new().read_info(&small[..]).unwrap();
        for n in 1..4 {
            let frame = reader.read_next_frame().unwrap().unwrap();
            assert!(frame.delay == n as u16 && frame.buffer[..] == picture(n), "{n}");
        }
        assert!(reader.read_next_frame().unwrap().is_none());
    }
}
