/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::fs;
use std::path::Path;

use crate::{Dictionary, Entry, Error, Reading, StrRef, Symbol, symbols};

const MAGIC: &[u8; 4] = b"KZKD";
const VERSION: u32 = 2;

impl Dictionary {
    pub fn load(path: &Path) -> Result<Dictionary, Error> {
        Dictionary::from_bytes(&fs::read(path)?)
    }

    pub fn save(&self, path: &Path) -> Result<(), Error> {
        fs::write(path, self.to_bytes())?;
        Ok(())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Vec::new();
        w.extend_from_slice(MAGIC);
        put_u32(&mut w, VERSION);

        put_u32(&mut w, self.pos.len() as u32);
        for p in &self.pos {
            put_str(&mut w, p);
        }
        for &c in &self.connection {
            w.extend_from_slice(&c.to_le_bytes());
        }
        for &b in &self.boundary {
            w.extend_from_slice(&b.to_le_bytes());
        }

        put_u32(&mut w, self.strings.len() as u32);
        w.extend_from_slice(self.strings.as_bytes());

        put_u32(&mut w, self.readings.len() as u32);
        for r in &self.readings {
            put_u32(&mut w, r.key.offset);
            put_u32(&mut w, r.key.len);
            put_u32(&mut w, r.entries_start);
            put_u32(&mut w, r.entries_end);
        }

        put_u32(&mut w, self.entries.len() as u32);
        for e in &self.entries {
            w.extend_from_slice(&e.lid.to_le_bytes());
            w.extend_from_slice(&e.rid.to_le_bytes());
            w.extend_from_slice(&e.cost.to_le_bytes());
            put_u32(&mut w, e.surface.offset);
            put_u32(&mut w, e.surface.len);
        }

        put_u32(&mut w, self.symbols.len() as u32);
        for s in &self.symbols {
            put_str(&mut w, &s.surface);
            put_str(&mut w, &s.name);
            put_u32(&mut w, s.keys.len() as u32);
            for key in &s.keys {
                put_str(&mut w, key);
            }
        }
        w
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Dictionary, Error> {
        let mut r = Reader { bytes, pos: 0 };
        if r.take(4)? != MAGIC {
            return Err(Error::Format("bad magic".into()));
        }
        let version = r.u32()?;
        if version != VERSION {
            return Err(Error::Format(format!("unsupported version {version}")));
        }

        let pos_count = r.u32()? as usize;
        let mut pos = Vec::with_capacity(pos_count);
        for _ in 0..pos_count {
            pos.push(r.prefixed_string()?);
        }
        let connection = (0..pos_count * pos_count)
            .map(|_| r.i16())
            .collect::<Result<_, _>>()?;
        let boundary = (0..(pos_count * pos_count).div_ceil(64))
            .map(|_| r.u64())
            .collect::<Result<_, _>>()?;

        let strings = r.prefixed_string()?;

        let reading_count = r.u32()? as usize;
        let mut readings = Vec::with_capacity(reading_count);
        for _ in 0..reading_count {
            readings.push(Reading {
                key: StrRef {
                    offset: r.u32()?,
                    len: r.u32()?,
                },
                entries_start: r.u32()?,
                entries_end: r.u32()?,
            });
        }

        let entry_count = r.u32()? as usize;
        let mut entries = Vec::with_capacity(entry_count);
        for _ in 0..entry_count {
            entries.push(Entry {
                lid: r.u16()?,
                rid: r.u16()?,
                cost: r.i16()?,
                surface: StrRef {
                    offset: r.u32()?,
                    len: r.u32()?,
                },
            });
        }

        let symbol_count = r.u32()?;
        let symbols = (0..symbol_count)
            .map(|_| {
                Ok(Symbol {
                    surface: r.prefixed_string()?,
                    name: r.prefixed_string()?,
                    keys: (0..r.u32()?)
                        .map(|_| r.prefixed_string())
                        .collect::<Result<_, _>>()?,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        if r.pos != bytes.len() {
            return Err(Error::Format("trailing data".into()));
        }

        let dict = Dictionary {
            pos,
            connection,
            boundary,
            strings,
            readings,
            entries,
            symbol_index: symbols::index(&symbols),
            symbols,
        };
        dict.validate()?;
        Ok(dict)
    }

    fn validate(&self) -> Result<(), Error> {
        let n = self.pos.len();
        let str_ok = |s: StrRef| {
            let end = s.offset as usize + s.len as usize;
            end <= self.strings.len()
                && self.strings.is_char_boundary(s.offset as usize)
                && self.strings.is_char_boundary(end)
        };
        for r in &self.readings {
            if !str_ok(r.key)
                || r.entries_start > r.entries_end
                || r.entries_end as usize > self.entries.len()
            {
                return Err(Error::Format("bad reading record".into()));
            }
        }
        for e in &self.entries {
            if !str_ok(e.surface) || e.lid as usize >= n || e.rid as usize >= n {
                return Err(Error::Format("bad entry record".into()));
            }
        }
        Ok(())
    }
}

fn put_u32(w: &mut Vec<u8>, v: u32) {
    w.extend_from_slice(&v.to_le_bytes());
}

fn put_str(w: &mut Vec<u8>, s: &str) {
    put_u32(w, s.len() as u32);
    w.extend_from_slice(s.as_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.bytes.len());
        let end = end.ok_or_else(|| Error::Format("truncated".into()))?;
        let s = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn i16(&mut self) -> Result<i16, Error> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn prefixed_string(&mut self) -> Result<String, Error> {
        let len = self.u32()? as usize;
        String::from_utf8(self.take(len)?.to_vec())
            .map_err(|_| Error::Format("invalid utf-8".into()))
    }
}
