//! Mouse pointers from the game's program (`PMAIL.EXE`).
//!
//! The engine loads its pointers from the program's resources
//! (`0x40b400`, `LoadCursorA`): `IDI_APPCURSOR_UP`, `_DOWN`, `_PRIOR` and
//! `_NEXT` while the history is dragged with the middle button
//! (`_CENTER` is never used). A named cursor group (`RT_GROUP_CURSOR`)
//! points to a cursor (`RT_CURSOR`): its hot spot, then a Windows bitmap
//! with the colour rows followed by the transparency mask, both upside
//! down.

use std::path::Path;
use std::sync::Arc;

use vnr_core::{Pointer, Sprite};

const RT_CURSOR: u32 = 1;
const RT_GROUP_CURSOR: u32 = 12;

/// The pointers of a history drag, in the order of [`Pointers`]' fields.
const NAMES: [&str; 4] = [
    "IDI_APPCURSOR_UP",
    "IDI_APPCURSOR_DOWN",
    "IDI_APPCURSOR_PRIOR",
    "IDI_APPCURSOR_NEXT",
];

/// The pointers shown while the history is dragged (`0x406b59`): one
/// entry back or forward, a page back or forward.
pub struct Pointers {
    pub back: Arc<Pointer>,
    pub forward: Arc<Pointer>,
    pub page_back: Arc<Pointer>,
    pub page_forward: Arc<Pointer>,
}

impl Pointers {
    /// From the first program in `root` that has them all.
    pub fn find(root: &Path) -> Option<Self> {
        let mut programs: Vec<_> = std::fs::read_dir(root)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            })
            .collect();
        programs.sort();
        programs
            .iter()
            .find_map(|path| Self::from_program(&std::fs::read(path).ok()?))
    }

    /// From a program's bytes.
    pub fn from_program(exe: &[u8]) -> Option<Self> {
        let resources = Resources::of(exe)?;
        let [back, forward, page_back, page_forward] =
            NAMES.map(|name| resources.cursor(name).map(Arc::new));
        Some(Self {
            back: back?,
            forward: forward?,
            page_back: page_back?,
            page_forward: page_forward?,
        })
    }

    /// The pointer of a move of `steps` entries (negative is back);
    /// `None` when still, which shows the usual arrow.
    pub fn for_steps(&self, steps: i32) -> Option<Arc<Pointer>> {
        let pointer = match steps {
            0 => return None,
            -1 => &self.back,
            1 => &self.forward,
            ..0 => &self.page_back,
            _ => &self.page_forward,
        };
        Some(pointer.clone())
    }
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The name or number of a resource.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Id {
    Number(u32),
    Name(String),
}

/// A program's resource section and where it is loaded.
struct Resources<'a> {
    section: &'a [u8],
    /// Address of the section once loaded, to which data entries point.
    address: u32,
}

impl<'a> Resources<'a> {
    fn of(exe: &'a [u8]) -> Option<Self> {
        let pe = u32_at(exe, 0x3c)? as usize;
        if exe.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let sections = usize::from(u16_at(exe, pe + 6)?);
        let optional = pe + 24;
        let optional_size = usize::from(u16_at(exe, pe + 20)?);
        // The data directories start at 96 (PE32) or 112 (PE32+); the
        // resources are the third.
        let directories = match u16_at(exe, optional)? {
            0x10b => optional + 96,
            0x20b => optional + 112,
            _ => return None,
        };
        let rva = u32_at(exe, directories + 2 * 8)?;
        let table = optional + optional_size;
        (0..sections).find_map(|i| {
            let header = table + i * 40;
            let address = u32_at(exe, header + 12)?;
            let size = u32_at(exe, header + 16)?;
            let raw = u32_at(exe, header + 20)? as usize;
            if rva == 0 || !(address..address.checked_add(size)?).contains(&rva) {
                return None;
            }
            Some(Self {
                section: exe.get(raw..raw.checked_add(size as usize)?)?,
                address,
            })
        })
    }

    /// The entries of the directory at `at`, as `(id, offset)`; an
    /// offset with its top bit set is another directory.
    fn entries(&self, at: usize) -> Option<Vec<(Id, u32)>> {
        let count = usize::from(u16_at(self.section, at + 12)?)
            + usize::from(u16_at(self.section, at + 14)?);
        (0..count)
            .map(|i| {
                let entry = at + 16 + i * 8;
                let name = u32_at(self.section, entry)?;
                let offset = u32_at(self.section, entry + 4)?;
                let id = if name & 0x8000_0000 != 0 {
                    Id::Name(self.name((name & 0x7fff_ffff) as usize)?)
                } else {
                    Id::Number(name)
                };
                Some((id, offset))
            })
            .collect()
    }

    /// A resource name: its length in UTF-16 units, then the units.
    fn name(&self, at: usize) -> Option<String> {
        let len = usize::from(u16_at(self.section, at)?);
        let units: Option<Vec<u16>> = (0..len)
            .map(|i| u16_at(self.section, at + 2 + i * 2))
            .collect();
        String::from_utf16(&units?).ok()
    }

    /// The data of resource `kind`/`id`, in its first language.
    fn find(&self, kind: u32, id: &Id) -> Option<&'a [u8]> {
        let directory =
            |offset: u32| (offset & 0x8000_0000 != 0).then_some((offset & 0x7fff_ffff) as usize);
        let same = |found: &Id| match (found, id) {
            (Id::Name(a), Id::Name(b)) => a.eq_ignore_ascii_case(b),
            (a, b) => a == b,
        };
        let types = self.entries(0)?;
        let (_, names) = types.iter().find(|(t, _)| *t == Id::Number(kind))?;
        let names = self.entries(directory(*names)?)?;
        let (_, languages) = names.iter().find(|(n, _)| same(n))?;
        let languages = self.entries(directory(*languages)?)?;
        let data = languages.first()?.1 as usize;
        let rva = u32_at(self.section, data)?;
        let size = u32_at(self.section, data + 4)? as usize;
        let start = rva.checked_sub(self.address)? as usize;
        self.section.get(start..start.checked_add(size)?)
    }

    /// Cursor group `name`: its first cursor.
    fn cursor(&self, name: &str) -> Option<Pointer> {
        let group = self.find(RT_GROUP_CURSOR, &Id::Name(name.into()))?;
        // A 6-byte header, then 14-byte entries ending with the id.
        if u16_at(group, 4)? == 0 {
            return None;
        }
        let id = u16_at(group, 6 + 12)?;
        decode(self.find(RT_CURSOR, &Id::Number(u32::from(id)))?)
    }
}

/// A cursor resource: the hot spot, then a bitmap twice as high as the
/// cursor, its colours (1, 4 or 8 bits through a palette) and below them
/// the mask (1 bit, set where it is transparent).
fn decode(data: &[u8]) -> Option<Pointer> {
    let hot = (u32::from(u16_at(data, 0)?), u32::from(u16_at(data, 2)?));
    let bitmap = data.get(4..)?;
    let header = u32_at(bitmap, 0)? as usize;
    let width = u32_at(bitmap, 4)?;
    let height = u32_at(bitmap, 8)? / 2;
    let bits = u32::from(u16_at(bitmap, 14)?);
    if !matches!(bits, 1 | 4 | 8) || width == 0 || width > 256 || height == 0 || height > 256 {
        return None;
    }
    let used = u32_at(bitmap, 32)?;
    let colours = if used == 0 { 1 << bits } else { used } as usize;
    let palette = bitmap.get(header..header + colours * 4)?;
    let pixels = &bitmap[header + colours * 4..];
    let row = |bits_per_pixel: u32| (width * bits_per_pixel).div_ceil(32) as usize * 4;
    let (colour_row, mask_row) = (row(bits), row(1));
    let mask_start = colour_row * height as usize;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        // Rows are stored bottom up.
        let stored = height as usize - 1 - y;
        for x in 0..width as usize {
            let bit = |start: usize, stride: usize, bits: u32| -> Option<usize> {
                let index = x * bits as usize;
                let byte = *pixels.get(start + stored * stride + index / 8)?;
                let shift = 8 - bits as usize - index % 8;
                Some(usize::from(byte >> shift) & ((1 << bits) - 1))
            };
            let colour = bit(0, colour_row, bits)?;
            let transparent = bit(mask_start, mask_row, 1)? == 1;
            let p = palette.get(colour * 4..colour * 4 + 3)?;
            if transparent {
                // Where the mask is set, a colour other than black
                // inverts the screen; none of these cursors does.
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
    }
    Some(Pointer {
        sprite: Sprite {
            width,
            height,
            pixels: rgba,
        },
        hot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2 × 2 one-bit cursor: white, black / transparent, white.
    #[test]
    fn decodes_a_cursor() {
        let mut data = vec![1, 0, 0, 0];
        let mut header = vec![0u8; 40];
        header[0] = 40;
        header[4] = 2;
        header[8] = 4;
        header[12] = 1;
        header[14] = 1;
        data.extend_from_slice(&header);
        data.extend_from_slice(&[0, 0, 0, 0, 255, 255, 255, 0]);
        // Colours, bottom row first: (transparent, white), (white, black).
        data.extend_from_slice(&[0b0100_0000, 0, 0, 0]);
        data.extend_from_slice(&[0b1000_0000, 0, 0, 0]);
        // Mask, bottom row first.
        data.extend_from_slice(&[0b1000_0000, 0, 0, 0]);
        data.extend_from_slice(&[0, 0, 0, 0]);
        let pointer = decode(&data).unwrap();
        assert_eq!(pointer.hot, (1, 0));
        assert_eq!((pointer.sprite.width, pointer.sprite.height), (2, 2));
        assert_eq!(
            pointer.sprite.pixels,
            [
                255, 255, 255, 255, 0, 0, 0, 255, // top row
                0, 0, 0, 0, 255, 255, 255, 255, // bottom row
            ]
        );
    }

    /// The four pointers of a history drag, from the game's program
    /// (needs `ADV2_GAME_DIR`).
    #[test]
    fn reads_the_programs_pointers() {
        let Some(dir) = std::env::var_os("ADV2_GAME_DIR") else {
            eprintln!("ADV2_GAME_DIR not set, skipping");
            return;
        };
        let pointers = Pointers::find(Path::new(&dir)).expect("pointers");
        for steps in [-4, -1, 1, 4] {
            let pointer = pointers.for_steps(steps).unwrap();
            assert_eq!(pointer.hot, (15, 15));
            assert_eq!((pointer.sprite.width, pointer.sprite.height), (32, 32));
            let opaque = pointer
                .sprite
                .pixels
                .chunks_exact(4)
                .filter(|p| p[3] == 255);
            assert!(opaque.count() > 50, "{steps}");
        }
        assert!(pointers.for_steps(0).is_none());
        assert!(!Arc::ptr_eq(
            &pointers.for_steps(-1).unwrap(),
            &pointers.for_steps(-4).unwrap()
        ));
    }
}
