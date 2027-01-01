// The pictures that a test draws with Imagick to give the application a photo: one plain colour, with noise over it or
// without, as a JPEG or as a TIFF. A plain one has the bytes that ImageMagick 7 writes; the noise is another one each
// time, there and here. Compiled inside backend.rs, with the application's data or without it.

use super::answers::property;

const IMAGE: &str = "Imagick";

/// `new Imagick`, without a picture yet.
pub(super) fn construct(class: &str, args: &[Value]) -> Option<Value> {
    match args {
        [] if class.trim_start_matches('\\') == IMAGE => Some(object(IMAGE, Vec::new())),
        _ => None,
    }
}

pub(super) fn method(target: &Value, name: &str, args: &[Value]) -> Result<Option<Value>> {
    let Some((class, properties)) = plain_object(target) else { return Ok(None) };
    let unknown = || -> Box<dyn std::error::Error> { format!("needs PHP (Imagick->{name}(), or what it is asked for)").into() };
    let set = |name: &str, value: Value| {
        super::set_property(target, name, value);
        Bool(true)
    };
    let of = |name: &str| property(&properties, name);
    let is_empty = *of("width") == Null;
    Ok(Some(match (class.as_str(), name, args) {
        (IMAGE, "newPseudoImage" | "newImage", [width, height, Text(colour)]) if is_empty => {
            let colour = if name == "newImage" { Some(colour.as_slice()) } else { colour.strip_prefix(b"xc:") };
            let colour = std::str::from_utf8(colour.ok_or_else(unknown)?)?;
            shade(colour).ok_or_else(unknown)?;
            for side in [width, height] {
                if !(1..=65_500).contains(&int_of(side)?) {
                    return Err(unknown());
                }
            }
            set("width", width.clone());
            set("height", height.clone());
            set("new", Bool(name == "newImage"));
            set("colour", text(colour))
        }
        // `Imagick::NOISE_UNIFORM` and `Imagick::NOISE_RANDOM`.
        (IMAGE, "addNoiseImage", [Int(1 | 7)]) if !is_empty && *of("noise") == Null => {
            // The same noise each time that the picture is written.
            let seed = i64::from_str_radix(&uuid4().replace('-', "")[..12], 16)?;
            set("seed", Int(seed));
            set("noise", args[0].clone())
        }
        // Which others there are depends on how ImageMagick was built.
        (IMAGE, "setImageFormat", [Text(format)]) if !is_empty && matches!(format.to_ascii_lowercase().as_slice(), b"jpeg" | b"jpg" | b"tiff" | b"tif" | b"png" | b"gif") => set("format", text(&String::from_utf8_lossy(format).to_lowercase())),
        (IMAGE, "setImageCompressionQuality", [Int(1..=100)]) if !is_empty => set("quality", args[0].clone()),
        // `Imagick::INTERLACE_PLANE`.
        (IMAGE, "setInterlaceScheme", [Int(3)]) if !is_empty => set("progressive", Bool(true)),
        (IMAGE, "getImageWidth", []) if !is_empty => of("width").clone(),
        (IMAGE, "getImageHeight", []) if !is_empty => of("height").clone(),
        (IMAGE, "getImageBlob" | "getImagesBlob", []) if !is_empty => {
            let (width, height) = (int_of(of("width"))? as usize, int_of(of("height"))? as usize);
            let shade = shade(&string(of("colour"))?).ok_or_else(unknown)?;
            let quality = if let Int(quality) = of("quality") { *quality } else { 92 };
            let (is_plain, progressive) = (*of("noise") == Null, *of("progressive") == Bool(true));
            let Text(format) = of("format") else { return Err(unknown()) };
            Text(match (format.as_slice(), shade) {
                (b"jpeg" | b"jpg", Shade::Grey(grey)) if is_plain => {
                    let jpeg = Jpeg { width, height, steps: steps(quality), blocks: Blocks::Same(grey) };
                    if progressive { jpeg.progressive() } else { jpeg.baseline() }
                }
                (b"jpeg" | b"jpg", Shade::Grey(grey)) if !progressive => {
                    let steps = steps(quality);
                    let blocks = noisy(width, height, grey, int_of(of("noise"))? == 7, int_of(of("seed"))? as u64, &steps);
                    Jpeg { width, height, steps, blocks: Blocks::Own(blocks) }.baseline()
                }
                (b"tiff" | b"tif", shade) if is_plain && !progressive && *of("new") == Bool(false) => tiff(width, height, &shade)?,
                _ => return Err(unknown()),
            })
        }
        (IMAGE, "clear", []) => {
            for (name, _) in &properties {
                set(name, Null);
            }
            Bool(true)
        }
        (IMAGE, ..) => return Err(unknown()),
        _ => return Ok(None),
    }))
}

/// What `getimagesizefromstring()` tells of a PNG, of a JPEG or of a TIFF; `false` of what is neither.
pub(crate) fn image_size(bytes: &[u8]) -> Result<Value> {
    const JPEG: i64 = 2;
    const PNG: i64 = 3;
    let size = |width: i64, height: i64, kind: i64, depth: &[(&str, u8)], mime: &str| {
        // PHP writes the sides in the text as 32 bits with a sign.
        let mut told = array_items(array![0 => width, 1 => height, 2 => kind, 3 => format!("width=\"{}\" height=\"{}\"", width as i32, height as i32)]);
        told.extend(depth.iter().map(|(name, count)| (text(name), Int(i64::from(*count)))));
        told.push((text("mime"), text(mime)));
        #[cfg(rust_data)]
        if crate::factories::PHP_VERSION_ID >= 80500 {
            told.extend(["width_unit", "height_unit"].map(|name| (text(name), text("px"))));
        }
        Array(told)
    };
    if let Some(header) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n").and_then(|chunks| chunks.get(8..17)) {
        let side = |at: usize| i64::from(u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]));
        return Ok(size(side(0), side(4), PNG, &[("bits", header[8])], "image/png"));
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return Ok(tiff_size(bytes).map_or(Bool(false), |(width, height, kind)| size(width, height, kind, &[], "image/tiff")));
    }
    let Some(mut rest) = bytes.strip_prefix(b"\xFF\xD8") else {
        return if bytes.starts_with(b"GIF8") || bytes.starts_with(b"RIFF") { Err("the size of an image that is no PNG or JPEG".into()) } else { Ok(Bool(false)) };
    };
    // The segments, up to the one that starts the frame.
    while let [0xFF, marker, high, low, segment @ ..] = rest {
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let [bits, height_high, height_low, width_high, width_low, channels, ..] = segment else { break };
            let side = |high: &u8, low: &u8| i64::from(u16::from_be_bytes([*high, *low]));
            return Ok(size(side(width_high, width_low), side(height_high, height_low), JPEG, &[("bits", *bits), ("channels", *channels)], "image/jpeg"));
        }
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        rest = rest.get(length + 2..).unwrap_or(&[]);
    }
    Ok(Bool(false))
}

/// The width and the height that the first list of a TIFF has, and its kind in PHP by the order of its bytes.
fn tiff_size(bytes: &[u8]) -> Option<(i64, i64, i64)> {
    let is_little = bytes.starts_with(b"II");
    let number = |at: usize, size: usize| -> Option<i64> {
        let digits = bytes.get(at..at.checked_add(size)?)?.iter();
        let join = |all: i64, byte: &u8| all << 8 | i64::from(*byte);
        Some(if is_little { digits.rev().fold(0, join) } else { digits.fold(0, join) })
    };
    let list = usize::try_from(number(4, 4)?).ok()?;
    let count = usize::try_from(number(list, 2)?).ok()?;
    // PHP reads the whole list, with the place of the next one.
    bytes.get(list..list + 2 + count * 12 + 4)?;
    let (mut width, mut height) = (0, 0);
    for entry in 0..count {
        let at = list + 2 + entry * 12;
        let side = match number(at, 2)? {
            0x100 => &mut width,
            0x101 => &mut height,
            _ => continue,
        };
        // One byte, two or four, and those with a sign, which PHP keeps as 32 bits without it; it skips any other.
        match number(at + 2, 2)? {
            1 | 6 => *side = number(at + 8, 1)?,
            3 => *side = number(at + 8, 2)?,
            8 => *side = i64::from(number(at + 8, 2)? as u16 as i16 as u32),
            4 | 9 => *side = number(at + 8, 4)?,
            _ => {}
        }
    }
    (width > 0 && height > 0).then_some((width, height, if is_little { 7 } else { 8 }))
}

enum Shade {
    Grey(u8),
    Nothing,
}

/// The names of colours that ImageMagick keeps in one channel. Its `gray` is the one of its own table, not that of CSS.
fn shade(name: &str) -> Option<Shade> {
    Some(Shade::Grey(match name {
        "gray" => 126,
        "grey" => 190,
        "gray90" | "grey90" => 229,
        "white" => 255,
        "black" => 0,
        "transparent" => return Some(Shade::Nothing),
        _ => return None,
    }))
}

// --- JPEG ---------------------------------------------------------------------------

/// The place of each frequency in the order of the file.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50,
    43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
/// How coarse each frequency is at quality 50, as the standard has it.
const STEPS: [i64; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56,
    68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

fn steps(quality: i64) -> [i64; 64] {
    let scale = if quality < 50 { 5000 / quality } else { 200 - quality * 2 };
    STEPS.map(|step| ((step * scale + 50) / 100).clamp(1, 255))
}

/// The frequencies of the blocks, each one in the order of the file.
enum Blocks {
    /// All of this grey: only the first block says its mean, and the rest that theirs is the same.
    Same(u8),
    Own(Vec<[i16; 64]>),
}

struct Jpeg {
    width: usize,
    height: usize,
    steps: [i64; 64],
    blocks: Blocks,
}

/// A symbol of the code, and the bits that go after it.
type Said = (u8, u32, u32);

/// A number as the format says it: how many bits it takes, and those bits.
fn sized(number: i32) -> (u8, u32) {
    let size = 32 - number.unsigned_abs().leading_zeros();
    let bits = if number < 0 { number - 1 } else { number } as u32;
    (size as u8, bits & ((1 << size) - 1))
}

impl Jpeg {
    fn count(&self) -> usize {
        self.width.div_ceil(8) * self.height.div_ceil(8)
    }

    /// The mean of a plain grey, rounded as the library does.
    fn mean(&self, grey: u8) -> i32 {
        let (mean, step) = ((i64::from(grey) - 128) * 64, self.steps[0] * 8);
        ((mean.abs() + step / 2) / step * mean.signum()) as i32
    }

    fn start(&self, frame: u8) -> Vec<u8> {
        let mut file = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01\0\0\x01\0\x01\0\0\xff\xdb\0\x43\0".to_vec();
        file.extend(ZIGZAG.map(|at| self.steps[at] as u8));
        file.extend([0xff, frame, 0, 11, 8]);
        file.extend((self.height as u16).to_be_bytes());
        file.extend((self.width as u16).to_be_bytes());
        file.extend([1, 1, 0x11, 0]);
        file
    }

    fn baseline(&self) -> Vec<u8> {
        let mut means: Vec<Said> = Vec::new();
        // Those of each block go after its mean.
        let mut rest: Vec<Vec<Said>> = Vec::new();
        match &self.blocks {
            Blocks::Same(grey) => {
                for at in 0..self.count() {
                    let (size, bits) = sized(if at == 0 { self.mean(*grey) } else { 0 });
                    means.push((size, bits, u32::from(size)));
                    rest.push(vec![(0, 0, 0)]);
                }
            }
            Blocks::Own(blocks) => {
                let mut before = 0;
                for block in blocks {
                    let (size, bits) = sized(i32::from(block[0]) - before);
                    before = i32::from(block[0]);
                    means.push((size, bits, u32::from(size)));
                    let (mut said, mut zeros) = (Vec::new(), 0u8);
                    for number in &block[1..] {
                        if *number == 0 {
                            zeros += 1;
                            continue;
                        }
                        while zeros > 15 {
                            said.push((0xf0, 0, 0));
                            zeros -= 16;
                        }
                        let (size, bits) = sized(i32::from(*number));
                        said.push((zeros << 4 | size, bits, u32::from(size)));
                        zeros = 0;
                    }
                    if zeros > 0 {
                        said.push((0, 0, 0));
                    }
                    rest.push(said);
                }
            }
        }
        let (of_means, of_rest) = (Code::of(means.iter()), Code::of(rest.iter().flatten()));
        let mut file = self.start(0xc0);
        of_means.write(0, &mut file);
        of_rest.write(0x10, &mut file);
        scan([0, 63, 0], &mut file);
        let mut out = Out { file, bits: 0, count: 0 };
        for (mean, rest) in means.iter().zip(&rest) {
            of_means.say(mean, &mut out);
            for said in rest {
                of_rest.say(said, &mut out);
            }
        }
        out.end(true)
    }

    /// The six passes that the library makes of a grey picture. Of a plain one, all but the means is empty.
    fn progressive(&self) -> Vec<u8> {
        let Blocks::Same(grey) = self.blocks else { return Vec::new() };
        let (count, mean) = (self.count(), self.mean(grey));
        let means: Vec<Said> = (0..count)
            .map(|at| {
                let (size, bits) = sized(if at == 0 { mean >> 1 } else { 0 });
                (size, bits, u32::from(size))
            })
            .collect();
        // The blocks that are empty go together, up to this number of them.
        let (mut empty, mut left) = (Vec::new(), count as u32);
        while left > 0 {
            let run = left.min(0x7fff);
            let size = run.ilog2();
            empty.push(((size as u8) << 4, run - (1 << size), size));
            left -= run;
        }
        let mut file = self.start(0xc2);
        for (kind, which, said) in [
            (0, [0, 0, 0x01], Some(&means)),
            (0x10, [1, 5, 0x02], Some(&empty)),
            (0x10, [6, 63, 0x02], Some(&empty)),
            (0x10, [1, 63, 0x21], Some(&empty)),
            (0, [0, 0, 0x10], None),
            (0x10, [1, 63, 0x10], Some(&empty)),
        ] {
            let code = said.map(|said| Code::of(said.iter()));
            if let Some(code) = &code {
                code.write(kind, &mut file);
            }
            scan(which, &mut file);
            let mut out = Out { file, bits: 0, count: 0 };
            match (&code, said) {
                (Some(code), Some(said)) => said.iter().for_each(|said| code.say(said, &mut out)),
                // The last bit of each mean.
                _ => (0..count).for_each(|_| out.push(mean as u32 & 1, 1)),
            }
            file = out.end(false);
        }
        file.extend([0xff, 0xd9]);
        file
    }
}

/// What a pass has: from which frequency to which, and of which bits.
fn scan(which: [u8; 3], file: &mut Vec<u8>) {
    file.extend([0xff, 0xda, 0, 8, 1, 1, 0]);
    file.extend(which);
}

struct Out {
    file: Vec<u8>,
    bits: u64,
    count: u32,
}

impl Out {
    fn push(&mut self, bits: u32, count: u32) {
        self.bits = self.bits << count | u64::from(bits);
        self.count += count;
        while self.count >= 8 {
            self.count -= 8;
            let byte = (self.bits >> self.count) as u8;
            self.file.push(byte);
            if byte == 0xff {
                self.file.push(0);
            }
        }
        self.bits &= (1 << self.count) - 1;
    }

    fn end(mut self, is_last: bool) -> Vec<u8> {
        if self.count > 0 {
            let left = 8 - self.count;
            self.push((1 << left) - 1, left);
        }
        if is_last {
            self.file.extend([0xff, 0xd9]);
        }
        self.file
    }
}

/// The shortest code for what is said, made as the library makes it: how many symbols have each length, and the symbols.
struct Code {
    counts: [u8; 16],
    symbols: Vec<u8>,
    codes: [(u32, u32); 256],
}

impl Code {
    fn of<'a>(said: impl Iterator<Item = &'a Said>) -> Code {
        // One more, which takes the code of only ones that the format does not allow.
        let mut times = [0u64; 257];
        times[256] = 1;
        for (symbol, ..) in said {
            times[usize::from(*symbol)] += 1;
        }
        let mut lengths = [0usize; 257];
        let mut groups: Vec<(u64, usize, Vec<usize>)> = (0..257).filter(|at| times[*at] > 0).map(|at| (times[at], at, vec![at])).collect();
        while groups.len() > 1 {
            // The two rarest ones, and of the same number the last.
            let mut rarest = || {
                let at = (0..groups.len()).min_by_key(|at| (groups[*at].0, std::cmp::Reverse(groups[*at].1))).unwrap_or(0);
                groups.swap_remove(at)
            };
            let (one, other) = (rarest(), rarest());
            let members: Vec<usize> = one.2.into_iter().chain(other.2).collect();
            members.iter().for_each(|at| lengths[*at] += 1);
            groups.push((one.0 + other.0, one.1, members));
        }
        let mut counts = [0usize; 258];
        lengths.iter().filter(|length| **length > 0).for_each(|length| counts[*length] += 1);
        // No code has more than 16 bits: a pair of longer ones takes the place of a shorter one.
        for length in (17..258).rev() {
            while counts[length] > 0 {
                let shorter = (1..length - 1).rev().find(|at| counts[*at] > 0).unwrap_or(1);
                counts[length] -= 2;
                counts[length - 1] += 1;
                counts[shorter + 1] += 2;
                counts[shorter] -= 1;
            }
        }
        if let Some(longest) = (1..17).rev().find(|at| counts[*at] > 0) {
            counts[longest] -= 1;
        }
        let mut symbols: Vec<usize> = (0..256).filter(|at| lengths[*at] > 0).collect();
        symbols.sort_by_key(|at| (lengths[*at], *at));
        let mut codes = [(0, 0); 256];
        let (mut code, mut next) = (0, symbols.iter());
        for (length, count) in counts.iter().enumerate().take(17).skip(1) {
            for symbol in next.by_ref().take(*count) {
                codes[*symbol] = (code, length as u32);
                code += 1;
            }
            code <<= 1;
        }
        Code { counts: std::array::from_fn(|at| counts[at + 1] as u8), symbols: symbols.into_iter().map(|at| at as u8).collect(), codes }
    }

    fn write(&self, kind: u8, file: &mut Vec<u8>) {
        file.extend([0xff, 0xc4]);
        file.extend((19 + self.symbols.len() as u16).to_be_bytes());
        file.push(kind);
        file.extend(self.counts);
        file.extend(&self.symbols);
    }

    fn say(&self, (symbol, bits, count): &Said, out: &mut Out) {
        let (code, length) = self.codes[usize::from(*symbol)];
        out.push(code, length);
        out.push(*bits, *count);
    }
}

/// The frequencies of a grey with noise over it: of any shade, or two shades up or down.
fn noisy(width: usize, height: usize, grey: u8, is_any: bool, mut seed: u64, steps: &[i64; 64]) -> Vec<[i16; 64]> {
    let waves: [[f32; 8]; 8] = std::array::from_fn(|wave| {
        let scale = if wave == 0 { 0.125f32.sqrt() } else { 0.5 };
        std::array::from_fn(|at| scale * ((2 * at + 1) as f32 * wave as f32 * std::f32::consts::PI / 16.0).cos())
    });
    (0..width.div_ceil(8) * height.div_ceil(8))
        .map(|_| {
            let mut shades = [[0f32; 8]; 8];
            for row in &mut shades {
                // The numbers of SplitMix64, of which each byte is as random as the others.
                seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut mixed = (seed ^ seed >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
                mixed ^= mixed >> 31;
                for (shade, random) in row.iter_mut().zip(mixed.to_le_bytes()) {
                    let random = f32::from(random);
                    *shade = if is_any { random } else { (f32::from(grey) + random / 64.0 - 2.0).round().clamp(0.0, 255.0) } - 128.0;
                }
            }
            let mut halfway = [[0f32; 8]; 8];
            for (row, shades) in halfway.iter_mut().zip(&shades) {
                for (sum, wave) in row.iter_mut().zip(&waves) {
                    *sum = shades.iter().zip(wave).map(|(shade, wave)| shade * wave).sum();
                }
            }
            std::array::from_fn(|at| {
                let (down, across) = (ZIGZAG[at] / 8, ZIGZAG[at] % 8);
                let sum: f32 = halfway.iter().zip(&waves[down]).map(|(row, wave)| row[across] * wave).sum();
                (sum / steps[ZIGZAG[at]] as f32).round() as i16
            })
        })
        .collect()
}

// --- TIFF ---------------------------------------------------------------------------

/// The picture as it is, of 16 bits a channel, and after it what it is.
fn tiff(width: usize, height: usize, shade: &Shade) -> Result<Vec<u8>> {
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const RATIONAL: u16 = 5;
    /// The white, and the three colours, that ImageMagick says of a picture that is all black, white or nothing.
    const COLOURS: &[u8] = b"\x85\xeb\x51\0\0\0\x80\0\xc3\xf5\xa8\0\0\0\0\x02\xcd\xcc\x4c\0\0\0\0\x01\xcd\xcc\x4c\0\0\0\x80\0\xcd\xcc\x4c\0\0\0\0\x02\x8f\xc2\xf5\0\0\0\0\x10";
    const WHITE: &[u8] = b"\x37\x1a\xa0\0\0\0\0\x02\x2b\x87\x0a\0\0\0\x20\0";
    let (channels, byte, has_colours) = match shade {
        Shade::Grey(grey) => (1, *grey, matches!(grey, 0 | 255)),
        Shade::Nothing => (2, 0, true),
    };
    // A larger one goes in strips of about a megabyte.
    let line = width * channels * 2;
    if height > (1 << 20) / line / 32 * 32 {
        return Err("needs PHP (a TIFF of Imagick that large)".into());
    }
    let size = line * height;
    let end = u32::try_from(size + 8)?;
    let (wide, high, channels) = (width as u32, height as u32, channels as u32);
    let mut said: Vec<(u16, u16, u32, u32)> = vec![
        (0x100, SHORT, 1, wide),
        (0x101, SHORT, 1, high),
        (0x102, SHORT, channels, if channels == 2 { 16 << 16 | 16 } else { 16 }),
        (0x103, SHORT, 1, 1),
        (0x106, SHORT, 1, 1),
        (0x10a, SHORT, 1, 1),
        (0x111, LONG, 1, 8),
        (0x112, SHORT, 1, 1),
        (0x115, SHORT, 1, channels),
        (0x116, SHORT, 1, high),
        (0x117, LONG, 1, size as u32),
        (0x11c, SHORT, 1, 1),
        (0x129, SHORT, 2, 1 << 16),
    ];
    if has_colours {
        let after = end + 2 + 12 * (15 + (channels - 1)) + 4;
        said.push((0x13e, RATIONAL, 2, after + COLOURS.len() as u32));
        said.push((0x13f, RATIONAL, 6, after));
    }
    if channels == 2 {
        said.push((0x152, SHORT, 1, 2));
    }
    let mut file = b"II*\0".to_vec();
    file.extend(end.to_le_bytes());
    file.resize(size + 8, byte);
    file.extend((said.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in said {
        file.extend([tag.to_le_bytes(), kind.to_le_bytes()].concat());
        file.extend([count.to_le_bytes(), value.to_le_bytes()].concat());
    }
    file.extend([0; 4]);
    if has_colours {
        file.extend(COLOURS);
        file.extend(WHITE);
    }
    Ok(file)
}
