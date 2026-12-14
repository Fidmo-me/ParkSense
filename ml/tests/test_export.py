# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Tests for export.py. All weights and vectors here are SYNTHETIC, not from a real model."""

import struct
import zlib

import pytest

import export
from export import (
    DTYPE_INT8,
    DTYPE_INT32,
    ExportFormatError,
    ModelFile,
    Tensor,
    TestVector,
    dequantize,
    dumps,
    loads,
    quantize_affine,
    quantize_symmetric,
)


def _model() -> ModelFile:
    return ModelFile(
        tensors=[
            Tensor("conv1.w", DTYPE_INT8, (2, 3, 1), 0.0625, 0, [1, -2, 3, -4, 127, -128]),
            Tensor("conv1.b", DTYPE_INT32, (2,), 0.00390625, 0, [100000, -5]),
            Tensor("fc.w", DTYPE_INT8, (5,), 0.5, 3, [0, 1, 2, 3, 4]),  # odd size -> padding
        ],
        vectors=[
            TestVector([1, 2, 3, 4, 5, 6, 7], [-1, 9], 0.25, -2, 0.125, 5),
            TestVector([0], [0]),
        ],
    )


def test_round_trip_in_memory_and_on_disk(tmp_path):
    model = _model()
    assert loads(dumps(model)) == model
    path = tmp_path / "model.psml"
    export.save(model, path)
    assert export.load(path) == model


def test_empty_model_round_trips():
    assert loads(dumps(ModelFile())) == ModelFile()


def test_crc32_check_value():
    assert zlib.crc32(b"123456789") == 0xCBF43926


def test_layout_of_a_tiny_file_matches_the_spec():
    model = ModelFile(
        [Tensor("fc1", DTYPE_INT8, (2, 2), 0.5, 0, [1, -2, 3, -4])],
        [TestVector([5, 6, 7], [8], 1.0, 0, 2.0, 1)],
    )
    buf = dumps(model)
    # 24 header + 52 layer entry + 4 data + (24 vector header + 4 input + 4 output) + 4 CRC
    assert len(buf) == 24 + 52 + 4 + 32 + 4 == 116
    assert buf[:4] == b"PSML"
    _magic, version, flags, n_layers, n_vec, vec_off, file_len = struct.unpack_from(
        "<4sHHIIII", buf
    )
    assert (version, flags, n_layers, n_vec, vec_off, file_len) == (1, 0, 1, 1, 80, 116)
    assert buf[24:40] == b"fc1" + b"\x00" * 13  # name, NUL padded
    assert buf[40:42] == bytes([DTYPE_INT8, 2])  # dtype, ndim
    assert struct.unpack_from("<4I", buf, 44) == (2, 2, 0, 0)  # dims
    assert struct.unpack_from("<fiII", buf, 60) == (0.5, 0, 76, 4)  # scale, zp, offset, length
    assert buf[76:80] == bytes([1, 254, 3, 252])  # int8 data, two's complement
    assert struct.unpack_from("<fifiII", buf, 80) == (1.0, 0, 2.0, 1, 3, 1)
    assert buf[104:108] == bytes([5, 6, 7, 0])  # input + pad
    assert buf[108:112] == bytes([8, 0, 0, 0])  # output + pad
    assert struct.unpack_from("<I", buf, 112)[0] == zlib.crc32(buf[:112])


def test_reader_rejects_corruption():
    buf = bytearray(dumps(_model()))
    flipped = bytearray(buf)
    flipped[100] ^= 0x01
    with pytest.raises(ExportFormatError, match="CRC"):
        loads(bytes(flipped))
    with pytest.raises(ExportFormatError):
        loads(bytes(buf[:-1]))
    with pytest.raises(ExportFormatError):
        loads(b"")
    with pytest.raises(ExportFormatError):
        loads(bytes(buf) + b"\x00")


def _refix_crc(buf: bytearray) -> bytes:
    buf[-4:] = struct.pack("<I", zlib.crc32(bytes(buf[:-4])) & 0xFFFFFFFF)
    return bytes(buf)


def test_reader_rejects_bad_magic_version_and_flags_even_with_valid_crc():
    good = dumps(_model())
    bad_magic = bytearray(good)
    bad_magic[0:4] = b"XXXX"
    with pytest.raises(ExportFormatError, match="magic"):
        loads(_refix_crc(bad_magic))
    bad_version = bytearray(good)
    bad_version[4:6] = struct.pack("<H", 2)
    with pytest.raises(ExportFormatError, match="version"):
        loads(_refix_crc(bad_version))
    bad_flags = bytearray(good)
    bad_flags[6:8] = struct.pack("<H", 1)
    with pytest.raises(ExportFormatError, match="flags"):
        loads(_refix_crc(bad_flags))


def test_reader_rejects_inconsistent_layer_entry_even_with_valid_crc():
    buf = bytearray(dumps(_model()))
    # first layer entry starts at 24: corrupt data_len (offset 24 + 48)
    buf[24 + 48 : 24 + 52] = struct.pack("<I", 7)
    with pytest.raises(ExportFormatError, match="data_len"):
        loads(_refix_crc(buf))


def test_writer_validates_input():
    with pytest.raises(ExportFormatError):
        dumps(ModelFile([Tensor("a", DTYPE_INT8, (2,), 1.0, 0, [1, 2, 3])]))  # shape mismatch
    with pytest.raises(ExportFormatError):
        dumps(ModelFile([Tensor("a", DTYPE_INT8, (1,), 1.0, 0, [128])]))  # out of int8 range
    with pytest.raises(ExportFormatError):
        dumps(ModelFile([Tensor("x" * 17, DTYPE_INT8, (1,), 1.0, 0, [1])]))  # name too long
    with pytest.raises(ExportFormatError):
        dumps(ModelFile([Tensor("a", DTYPE_INT8, (1,), 0.0, 0, [1])]))  # scale must be > 0
    with pytest.raises(ExportFormatError):
        dumps(ModelFile([Tensor("a", DTYPE_INT8, (1,), 1.0, 0, [1])] * 2))  # duplicate names
    with pytest.raises(ExportFormatError):
        dumps(ModelFile([Tensor("a", 9, (1,), 1.0, 0, [1])]))  # unknown dtype
    with pytest.raises(ExportFormatError):
        dumps(ModelFile(vectors=[TestVector([300], [0])]))  # vector value out of int8 range


def test_quantize_symmetric_error_bound():
    vals = [0.0, 0.3, -1.27, 0.5, 1.0, -0.001]  # SYNTHETIC
    q, scale = quantize_symmetric(vals)
    assert max(abs(v) for v in q) == 127
    back = dequantize(q, scale)
    assert all(abs(a - b) <= scale / 2 + 1e-9 for a, b in zip(vals, back, strict=True))


def test_quantize_affine_represents_zero_exactly_and_stays_in_range():
    vals = [0.5, 1.5, 3.0, 2.0]  # SYNTHETIC, all positive: the range is extended to include 0
    q, scale, zp = quantize_affine(vals)
    assert all(-128 <= v <= 127 for v in q)
    back = dequantize(q, scale, zp)
    assert all(abs(a - b) <= scale / 2 + 1e-9 for a, b in zip(vals, back, strict=True))
    q0, s0, z0 = quantize_affine([0.0, 0.0])
    assert q0 == [z0, z0] and s0 == 1.0
