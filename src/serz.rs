//! Čtecí parser binárního formátu SERZ (soubory `.bin` v Train Simulator Classic).
//!
//! Formát (reverzně zjištěný, odpovídá výstupu `serz.exe`):
//! * hlavička: `b"SERZ"` + 4 bajty verze
//! * příkaz:   `0xFF <typ> …` = plný příkaz, uloží se do cache řádků (255 slotů, dokola)
//!             `<bajt 0..=0xFE>` = odkaz na dříve uložený řádek, následují jen data
//! * typy:     `P` otevření tagu (název, u32 id, u32 počet dětí)
//!             `p` zavření tagu (název)
//!             `V` hodnota (název, typ, hodnota)
//!             `A` pole (název, typ, u8 počet, hodnoty)
//!             `N` nil, `R` reference (název, u32), `B` blob (u32 délka, data),
//!             `C` hlavička (5 bajtů) – i ona zabírá slot v cache
//! * řetězce:  u16 index do tabulky; `0xFFFF` = nový řetězec (u32 délka ve ZNACÍCH + UTF-8)
//!
//! Parser soubor jen čte, nic nemění.

pub trait Visitor {
    fn open(&mut self, _name: &str) {}
    fn close(&mut self, _name: &str) {}
    /// `text` je `Some` jen pro textové hodnoty (cDeltaString); čísla se přeskakují.
    fn value(&mut self, _name: &str, _text: Option<&str>) {}
}

pub fn is_serz(d: &[u8]) -> bool {
    d.len() >= 8 && &d[..4] == b"SERZ"
}

#[derive(Clone, Copy)]
enum Ty {
    Fixed(usize),
    Str,
}

#[derive(Clone, Copy)]
enum Entry {
    Open(usize),
    Close(usize),
    Val(usize, Ty),
    Arr(Ty),
    Nil,
    Ref,
    Blob,
    Hdr,
}

struct Rd<'a> {
    d: &'a [u8],
    i: usize,
    strings: Vec<String>,
}

impl<'a> Rd<'a> {
    fn err<T>(&self, m: &str) -> Result<T, String> {
        Err(format!("{m} (pozice {})", self.i))
    }

    fn skip(&mut self, n: usize) -> Result<(), String> {
        if self.i + n > self.d.len() {
            return self.err("neočekávaný konec souboru");
        }
        self.i += n;
        Ok(())
    }

    fn u8(&mut self) -> Result<u8, String> {
        match self.d.get(self.i) {
            Some(&v) => {
                self.i += 1;
                Ok(v)
            }
            None => self.err("neočekávaný konec souboru"),
        }
    }

    fn u16(&mut self) -> Result<u16, String> {
        if self.i + 2 > self.d.len() {
            return self.err("neočekávaný konec souboru");
        }
        let v = u16::from_le_bytes([self.d[self.i], self.d[self.i + 1]]);
        self.i += 2;
        Ok(v)
    }

    fn u32(&mut self) -> Result<u32, String> {
        if self.i + 4 > self.d.len() {
            return self.err("neočekávaný konec souboru");
        }
        let b = &self.d[self.i..self.i + 4];
        self.i += 4;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Přečte řetězcový token a vrátí index do tabulky řetězců.
    fn string(&mut self) -> Result<usize, String> {
        let idx = self.u16()?;
        if idx != 0xFFFF {
            let idx = idx as usize;
            if idx >= self.strings.len() {
                return self.err("neplatný index řetězce");
            }
            return Ok(idx);
        }
        let chars = self.u32()? as usize;
        let start = self.i;
        let mut end = start;
        for _ in 0..chars {
            let b = match self.d.get(end) {
                Some(&b) => b,
                None => return self.err("řetězec přesahuje konec souboru"),
            };
            end += if b < 0x80 {
                1
            } else if b >= 0xF0 {
                4
            } else if b >= 0xE0 {
                3
            } else if b >= 0xC0 {
                2
            } else {
                1
            };
        }
        if end > self.d.len() {
            return self.err("řetězec přesahuje konec souboru");
        }
        let s = String::from_utf8_lossy(&self.d[start..end]).into_owned();
        self.i = end;
        self.strings.push(s);
        Ok(self.strings.len() - 1)
    }

    fn ty(&self, idx: usize) -> Result<Ty, String> {
        Ok(match self.strings[idx].as_str() {
            "bool" | "sInt8" | "sUInt8" => Ty::Fixed(1),
            "sInt16" | "sUInt16" => Ty::Fixed(2),
            "sInt32" | "sUInt32" | "sFloat32" => Ty::Fixed(4),
            "sInt64" | "sUInt64" | "sFloat64" => Ty::Fixed(8),
            "cDeltaString" => Ty::Str,
            other => return self.err(&format!("neznámý datový typ {other:?}")),
        })
    }

    fn value(&mut self, t: Ty) -> Result<Option<usize>, String> {
        match t {
            Ty::Str => Ok(Some(self.string()?)),
            Ty::Fixed(n) => {
                self.skip(n)?;
                Ok(None)
            }
        }
    }
}

pub fn walk<V: Visitor>(d: &[u8], v: &mut V) -> Result<(), String> {
    if !is_serz(d) {
        return Err("není SERZ soubor".into());
    }
    let mut r = Rd { d, i: 8, strings: Vec::new() };
    let mut cache: [Option<Entry>; 255] = [None; 255];
    let mut slot = 0usize;

    while r.i < d.len() {
        let b = r.u8()?;
        if b == 0xFF {
            let cmd = r.u8()?;
            let e = match cmd {
                0x50 => {
                    let n = r.string()?;
                    r.skip(8)?;
                    v.open(&r.strings[n]);
                    Entry::Open(n)
                }
                0x70 => {
                    let n = r.string()?;
                    v.close(&r.strings[n]);
                    Entry::Close(n)
                }
                0x56 => {
                    let n = r.string()?;
                    let t = r.string()?;
                    let t = r.ty(t)?;
                    let val = r.value(t)?;
                    v.value(&r.strings[n], val.map(|x| r.strings[x].as_str()));
                    Entry::Val(n, t)
                }
                0x41 => {
                    r.string()?;
                    let t = r.string()?;
                    let t = r.ty(t)?;
                    let c = r.u8()?;
                    for _ in 0..c {
                        r.value(t)?;
                    }
                    Entry::Arr(t)
                }
                0x4E => Entry::Nil,
                0x52 => {
                    r.string()?;
                    r.skip(4)?;
                    Entry::Ref
                }
                0x42 => {
                    let n = r.u32()? as usize;
                    r.skip(n)?;
                    Entry::Blob
                }
                0x43 => {
                    r.skip(5)?;
                    Entry::Hdr
                }
                _ => {
                    r.i -= 1;
                    return r.err(&format!("neznámý příkaz 0x{cmd:02X}"));
                }
            };
            cache[slot] = Some(e);
            slot = (slot + 1) % 255;
        } else {
            let e = match cache[b as usize] {
                Some(e) => e,
                None => {
                    r.i -= 1;
                    return r.err("odkaz na prázdný řádek cache");
                }
            };
            match e {
                Entry::Open(n) => {
                    r.skip(8)?;
                    v.open(&r.strings[n]);
                }
                Entry::Close(n) => v.close(&r.strings[n]),
                Entry::Val(n, t) => {
                    let val = r.value(t)?;
                    v.value(&r.strings[n], val.map(|x| r.strings[x].as_str()));
                }
                Entry::Arr(t) => {
                    let c = r.u8()?;
                    for _ in 0..c {
                        r.value(t)?;
                    }
                }
                Entry::Nil => {}
                Entry::Ref => r.skip(4)?,
                Entry::Blob => {
                    let n = r.u32()? as usize;
                    r.skip(n)?;
                }
                Entry::Hdr => r.skip(5)?,
            }
        }
    }
    Ok(())
}
