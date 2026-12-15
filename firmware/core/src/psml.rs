// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-16); the team must review and understand it before use.
//! Reader for the PSML model file (`ml/EXPORT_FORMAT.md`, writer `ml/src/export.py`).
//!
//! Container format only: it validates the file and hands out tensors and test vectors as
//! views into the buffer (no allocation, `no_std`). It does NOT run a model: the inference
//! arithmetic belongs to the students' model (rule A3.3). Every check listed in
//! `EXPORT_FORMAT.md`, "Проверки читателя", is done in `Psml::parse`, mirroring
//! `export.loads`. The golden file `testdata/psml_golden.bin` is written by `ml/src/parity.py`.

const HEADER: usize = 24;
const ENTRY: usize = 52;
const VECTOR_HEADER: usize = 24;
const FOOTER: usize = 4;
const NAME_LEN: usize = 16;

pub const MAGIC: &[u8; 4] = b"PSML";
pub const VERSION: u16 = 1;

/// CRC-32/ISO-HDLC (as `zlib.crc32`), bitwise, no table.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn bytes<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    bytes(b, at).map(u16::from_le_bytes)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    bytes(b, at).map(u32::from_le_bytes)
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    bytes(b, at).map(i32::from_le_bytes)
}

fn f32_at(b: &[u8], at: usize) -> Option<f32> {
    bytes(b, at).map(f32::from_le_bytes)
}

const fn pad4(n: u64) -> u64 {
    (n + 3) & !3
}

fn good_scale(s: f32) -> bool {
    s.is_finite() && s > 0.0
}

/// Decode table entry `i` and check everything that does not depend on other entries.
/// Returns the tensor (with an empty data view), its declared offset and length.
fn decode_entry(buf: &[u8], i: usize) -> Result<(Tensor<'_>, u64, u64), TensorProblem> {
    use TensorProblem as P;
    let e = HEADER + ENTRY * i;
    let raw: &[u8] = buf.get(e..e + ENTRY).ok_or(P::Offset)?;
    let dtype = match raw[16] {
        0 => Dtype::Int8,
        1 => Dtype::Int32,
        _ => return Err(P::Dtype),
    };
    let ndim = raw[17];
    if u16_at(raw, 18) != Some(0) {
        return Err(P::Reserved);
    }
    let mut dims = [0u32; 4];
    for (k, d) in dims.iter_mut().enumerate() {
        *d = u32_at(raw, 20 + 4 * k).ok_or(P::Dims)?;
    }
    if !(1..=4).contains(&ndim) {
        return Err(P::Ndim);
    }
    let n = usize::from(ndim);
    if dims[..n].contains(&0) || dims[n..].iter().any(|&d| d != 0) {
        return Err(P::Dims);
    }
    let name_raw = &raw[..NAME_LEN];
    let end = name_raw.iter().rposition(|&c| c != 0).map_or(0, |p| p + 1);
    let name_bytes = &name_raw[..end];
    if name_bytes.is_empty() || name_bytes.iter().any(|&c| c == 0 || c > 127) {
        return Err(P::Name);
    }
    let name = core::str::from_utf8(name_bytes).map_err(|_| P::Name)?;
    let scale = f32_at(raw, 36).ok_or(P::Scale)?;
    if !good_scale(scale) {
        return Err(P::Scale);
    }
    let zero_point = i32_at(raw, 40).ok_or(P::Scale)?;
    let offset = u64::from(u32_at(raw, 44).ok_or(P::Offset)?);
    let data_len = u64::from(u32_at(raw, 48).ok_or(P::DataLen)?);
    let size: u64 = match dtype {
        Dtype::Int8 => 1,
        Dtype::Int32 => 4,
    };
    let numel: u64 = dims[..n].iter().map(|&d| u64::from(d)).product();
    if numel.checked_mul(size) != Some(data_len) {
        return Err(P::DataLen);
    }
    let tensor = Tensor {
        name,
        dtype,
        ndim,
        dims,
        scale,
        zero_point,
        data: &[],
    };
    Ok((tensor, offset, data_len))
}

/// Decode the vector at `pos`; returns it and the position after it.
fn decode_vector(buf: &[u8], pos: usize) -> Option<(TestVector<'_>, usize)> {
    let in_scale = f32_at(buf, pos)?;
    let in_zero_point = i32_at(buf, pos + 4)?;
    let out_scale = f32_at(buf, pos + 8)?;
    let out_zero_point = i32_at(buf, pos + 12)?;
    let in_len = u64::from(u32_at(buf, pos + 16)?);
    let out_len = u64::from(u32_at(buf, pos + 20)?);
    if !good_scale(in_scale) || !good_scale(out_scale) {
        return None;
    }
    let start = (pos + VECTOR_HEADER) as u64;
    let out_start = start + pad4(in_len);
    let next = out_start + pad4(out_len);
    if next > buf.len() as u64 {
        return None;
    }
    let (start, out_start, next) = (start as usize, out_start as usize, next as usize);
    let v = TestVector {
        in_scale,
        in_zero_point,
        out_scale,
        out_zero_point,
        input: &buf[start..start + in_len as usize],
        output: &buf[out_start..out_start + out_len as usize],
    };
    Some((v, next))
}

/// Iterator over the test vectors of a validated file.
pub struct Vectors<'a> {
    buf: &'a [u8],
    pos: usize,
    left: usize,
}

impl<'a> Iterator for Vectors<'a> {
    type Item = TestVector<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        let (v, next) = decode_vector(self.buf, self.pos)?;
        self.pos = next;
        self.left -= 1;
        Some(v)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dtype {
    Int8,
    Int32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TensorProblem {
    Dtype,
    Ndim,
    Dims,
    Reserved,
    Name,
    DuplicateName,
    Scale,
    DataLen,
    Offset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PsmlError {
    TooShort,
    LengthMismatch,
    BadMagic,
    BadVersion,
    BadFlags,
    BadCrc,
    BadSectionOffsets,
    BadTensor { index: u32, problem: TensorProblem },
    DataEndMismatch,
    BadVector { index: u32 },
    TrailingBytes,
}

/// One tensor, a view into the file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tensor<'a> {
    pub name: &'a str,
    pub dtype: Dtype,
    pub ndim: u8,
    pub dims: [u32; 4],
    pub scale: f32,
    pub zero_point: i32,
    data: &'a [u8],
}

impl<'a> Tensor<'a> {
    /// Number of elements.
    pub fn len(&self) -> usize {
        match self.dtype {
            Dtype::Int8 => self.data.len(),
            Dtype::Int32 => self.data.len() / 4,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Element `i` of an int8 tensor (`None` for int32 tensors or out of range).
    pub fn int8(&self, i: usize) -> Option<i8> {
        match self.dtype {
            Dtype::Int8 => self.data.get(i).map(|&b| b as i8),
            Dtype::Int32 => None,
        }
    }

    /// Element `i` of an int32 tensor (`None` for int8 tensors or out of range).
    pub fn int32(&self, i: usize) -> Option<i32> {
        match self.dtype {
            Dtype::Int32 => i32_at(self.data, i.checked_mul(4)?),
            Dtype::Int8 => None,
        }
    }
}

/// One test vector: quantized input and the expected quantized output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TestVector<'a> {
    pub in_scale: f32,
    pub in_zero_point: i32,
    pub out_scale: f32,
    pub out_zero_point: i32,
    input: &'a [u8],
    output: &'a [u8],
}

impl<'a> TestVector<'a> {
    pub fn input(&self) -> impl Iterator<Item = i8> + 'a {
        self.input.iter().map(|&b| b as i8)
    }

    pub fn output(&self) -> impl Iterator<Item = i8> + 'a {
        self.output.iter().map(|&b| b as i8)
    }

    pub fn input_len(&self) -> usize {
        self.input.len()
    }

    pub fn output_len(&self) -> usize {
        self.output.len()
    }
}

/// A validated PSML file.
#[derive(Debug, Clone, Copy)]
pub struct Psml<'a> {
    buf: &'a [u8],
    n_tensors: usize,
    n_vectors: usize,
    vectors_offset: usize,
}

impl<'a> Psml<'a> {
    /// Validate the whole file (all checks of `EXPORT_FORMAT.md`).
    pub fn parse(buf: &'a [u8]) -> Result<Self, PsmlError> {
        use PsmlError as E;
        if buf.len() < HEADER + FOOTER {
            return Err(E::TooShort);
        }
        if &buf[..4] != MAGIC {
            return Err(E::BadMagic);
        }
        if u16_at(buf, 4) != Some(VERSION) {
            return Err(E::BadVersion);
        }
        if u16_at(buf, 6) != Some(0) {
            return Err(E::BadFlags);
        }
        let field = |at| u32_at(buf, at).map(|v| v as usize).ok_or(E::TooShort);
        let (n_tensors, n_vectors, vectors_offset, file_len) =
            (field(8)?, field(12)?, field(16)?, field(20)?);
        if file_len != buf.len() {
            return Err(E::LengthMismatch);
        }
        let body = buf.len() - FOOTER;
        if u32_at(buf, body) != Some(crc32(&buf[..body])) {
            return Err(E::BadCrc);
        }
        let data_start = (HEADER as u64) + (ENTRY as u64) * (n_tensors as u64);
        if data_start > vectors_offset as u64 || vectors_offset > body || vectors_offset % 4 != 0 {
            return Err(E::BadSectionOffsets);
        }
        let mut expected = data_start;
        for i in 0..n_tensors {
            let bad = |problem| E::BadTensor {
                index: i as u32,
                problem,
            };
            let (t, offset, len) = decode_entry(buf, i).map_err(bad)?;
            if offset != expected {
                return Err(bad(TensorProblem::Offset));
            }
            if offset + len > buf.len() as u64 {
                return Err(bad(TensorProblem::DataLen));
            }
            for j in 0..i {
                if decode_entry(buf, j).map(|(o, _, _)| o.name) == Ok(t.name) {
                    return Err(bad(TensorProblem::DuplicateName));
                }
            }
            expected += pad4(len);
        }
        if expected != vectors_offset as u64 {
            return Err(E::DataEndMismatch);
        }
        let mut pos = vectors_offset;
        for i in 0..n_vectors {
            let (_, next) = decode_vector(buf, pos).ok_or(E::BadVector { index: i as u32 })?;
            pos = next;
        }
        if pos != body {
            return Err(E::TrailingBytes);
        }
        Ok(Self {
            buf,
            n_tensors,
            n_vectors,
            vectors_offset,
        })
    }

    pub fn n_tensors(&self) -> usize {
        self.n_tensors
    }

    pub fn n_vectors(&self) -> usize {
        self.n_vectors
    }

    pub fn tensor(&self, index: usize) -> Option<Tensor<'a>> {
        if index >= self.n_tensors {
            return None;
        }
        let (mut t, offset, len) = decode_entry(self.buf, index).ok()?;
        t.data = self.buf.get(offset as usize..(offset + len) as usize)?;
        Some(t)
    }

    pub fn find(&self, name: &str) -> Option<Tensor<'a>> {
        (0..self.n_tensors)
            .filter_map(|i| self.tensor(i))
            .find(|t| t.name == name)
    }

    /// Test vectors in file order.
    pub fn vectors(&self) -> Vectors<'a> {
        Vectors {
            buf: self.buf,
            pos: self.vectors_offset,
            left: self.n_vectors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: &[u8] = include_bytes!("../testdata/psml_golden.bin");

    /// Copy of the golden file with a change applied and the CRC recomputed, so that the
    /// check under test (not the CRC) is what rejects it.
    fn tampered(change: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
        let mut b = GOLDEN.to_vec();
        change(&mut b);
        let n = b.len();
        let crc = crc32(&b[..n - 4]);
        b[n - 4..].copy_from_slice(&crc.to_le_bytes());
        b
    }

    fn entry(i: usize) -> usize {
        HEADER + ENTRY * i
    }

    fn tensor_err(index: u32, problem: TensorProblem) -> Result<(), PsmlError> {
        Err(PsmlError::BadTensor { index, problem })
    }

    fn check(b: &[u8]) -> Result<(), PsmlError> {
        Psml::parse(b).map(|_| ())
    }

    #[test]
    fn crc32_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn golden_file_parses_to_the_values_written_by_python() {
        let f = Psml::parse(GOLDEN).unwrap();
        assert_eq!((f.n_tensors(), f.n_vectors()), (3, 2));

        let w = f.tensor(0).unwrap();
        assert_eq!(
            (w.name, w.dtype, w.ndim, w.dims),
            ("conv1.w", Dtype::Int8, 2, [2, 3, 0, 0])
        );
        assert_eq!((w.scale, w.zero_point, w.len()), (0.0078125, 0, 6));
        let vals: Vec<i8> = (0..6).map(|i| w.int8(i).unwrap()).collect();
        assert_eq!(vals, [-128, -1, 0, 1, 127, 5]);
        assert_eq!(w.int8(6), None);
        assert_eq!(w.int32(0), None);

        let b = f.find("conv1.b").unwrap();
        assert_eq!(
            (b.dtype, b.ndim, b.dims, b.scale),
            (Dtype::Int32, 1, [2, 0, 0, 0], 0.25)
        );
        assert_eq!(
            (b.int32(0), b.int32(1), b.int32(2)),
            (Some(i32::MIN), Some(i32::MAX), None)
        );
        assert_eq!(b.int8(0), None);

        let fc = f.find("fc.w").unwrap();
        assert_eq!(
            (fc.ndim, fc.dims, fc.scale, fc.zero_point),
            (4, [1, 1, 1, 3], 0.5, -3)
        );
        assert_eq!(
            (fc.int8(0), fc.int8(1), fc.int8(2)),
            (Some(7), Some(-7), Some(3))
        );
        assert!(f.find("nope").is_none());
        assert!(f.tensor(3).is_none());

        let v: Vec<TestVector> = f.vectors().collect();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].in_scale, v[0].in_zero_point), (0.125, -128));
        assert_eq!((v[0].out_scale, v[0].out_zero_point), (0.0625, 10));
        assert_eq!(v[0].input().collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
        assert_eq!(v[0].output().collect::<Vec<_>>(), [-1, -2]);
        assert_eq!((v[1].input_len(), v[1].output_len()), (8, 1));
        assert!(v[1].input().all(|x| x == 0));
        assert_eq!(v[1].output().collect::<Vec<_>>(), [127]);
        assert_eq!((v[1].out_scale, v[1].out_zero_point), (2.0, -5));
    }

    #[test]
    fn length_and_crc() {
        assert_eq!(check(&GOLDEN[..27]), Err(PsmlError::TooShort));
        assert_eq!(
            check(&GOLDEN[..GOLDEN.len() - 1]),
            Err(PsmlError::LengthMismatch)
        );
        let mut flipped = GOLDEN.to_vec();
        flipped[100] ^= 1;
        assert_eq!(check(&flipped), Err(PsmlError::BadCrc));
    }

    #[test]
    fn header_checks() {
        assert_eq!(check(&tampered(|b| b[0] = b'X')), Err(PsmlError::BadMagic));
        assert_eq!(check(&tampered(|b| b[4] = 2)), Err(PsmlError::BadVersion));
        assert_eq!(check(&tampered(|b| b[6] = 1)), Err(PsmlError::BadFlags));
        // vectors_offset not a multiple of 4
        assert_eq!(
            check(&tampered(|b| b[16] += 1)),
            Err(PsmlError::BadSectionOffsets)
        );
        // more tensors than fit before vectors_offset
        assert_eq!(
            check(&tampered(|b| b[8] = 200)),
            Err(PsmlError::BadSectionOffsets)
        );
    }

    #[test]
    fn tensor_entry_checks() {
        use TensorProblem::*;
        let e = entry(0);
        assert_eq!(check(&tampered(|b| b[e + 16] = 7)), tensor_err(0, Dtype));
        assert_eq!(check(&tampered(|b| b[e + 17] = 0)), tensor_err(0, Ndim));
        assert_eq!(check(&tampered(|b| b[e + 17] = 5)), tensor_err(0, Ndim));
        assert_eq!(check(&tampered(|b| b[e + 18] = 1)), tensor_err(0, Reserved));
        // dims[2] must be 0 for ndim 2
        assert_eq!(check(&tampered(|b| b[e + 28] = 1)), tensor_err(0, Dims));
        // dims[0] = 0
        assert_eq!(check(&tampered(|b| b[e + 20] = 0)), tensor_err(0, Dims));
        // scale 0 and NaN
        assert_eq!(
            check(&tampered(
                |b| b[e + 36..e + 40].copy_from_slice(&0f32.to_le_bytes())
            )),
            tensor_err(0, Scale)
        );
        assert_eq!(
            check(&tampered(
                |b| b[e + 36..e + 40].copy_from_slice(&f32::NAN.to_le_bytes())
            )),
            tensor_err(0, Scale)
        );
        // data_len that does not match the shape
        assert_eq!(check(&tampered(|b| b[e + 48] = 7)), tensor_err(0, DataLen));
        // offset of tensor 1 moved by 4
        let e1 = entry(1);
        assert_eq!(check(&tampered(|b| b[e1 + 44] += 4)), tensor_err(1, Offset));
    }

    #[test]
    fn tensor_name_checks() {
        use TensorProblem::*;
        let e = entry(0);
        assert_eq!(
            check(&tampered(|b| b[e..e + 16].fill(0))),
            tensor_err(0, Name)
        );
        // NUL inside the name: "co\0v1.w"
        assert_eq!(check(&tampered(|b| b[e + 2] = 0)), tensor_err(0, Name));
        assert_eq!(check(&tampered(|b| b[e] = 0xC3)), tensor_err(0, Name));
        // tensor 2 renamed to tensor 0's name
        let e2 = entry(2);
        assert_eq!(
            check(&tampered(|b| {
                let name = *b"conv1.w\0\0\0\0\0\0\0\0\0";
                b[e2..e2 + 16].copy_from_slice(&name);
            })),
            tensor_err(2, DuplicateName)
        );
    }

    #[test]
    fn vector_and_trailing_checks() {
        let vec_off = u32::from_le_bytes(GOLDEN[16..20].try_into().unwrap()) as usize;
        // in_scale of vector 0 = 0
        assert_eq!(
            check(&tampered(
                |b| b[vec_off..vec_off + 4].copy_from_slice(&0f32.to_le_bytes())
            )),
            Err(PsmlError::BadVector { index: 0 })
        );
        // in_len of vector 0 far too large
        assert_eq!(
            check(&tampered(|b| b[vec_off + 16] = 250)),
            Err(PsmlError::BadVector { index: 0 })
        );
        // one vector fewer announced: its bytes are left over before the CRC
        assert_eq!(
            check(&tampered(|b| b[12] = 1)),
            Err(PsmlError::TrailingBytes)
        );
    }

    #[test]
    fn data_section_must_end_at_vectors_offset() {
        // Grow tensor 2 from 3 to 5 int8 values: dims and data_len agree and its offset is
        // still right, but 5 bytes pad to 8, so the data section ends 4 bytes past
        // vectors_offset.
        let e2 = entry(2);
        let changed = tampered(|b| {
            b[e2 + 32] = 5; // dims[3] = 5
            b[e2 + 48] = 5; // data_len = 5 (pads to 8, data section ends 4 bytes late)
        });
        assert_eq!(check(&changed), Err(PsmlError::DataEndMismatch));
    }
}
