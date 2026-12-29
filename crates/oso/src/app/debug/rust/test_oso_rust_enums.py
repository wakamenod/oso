"""oso's formatter for Rust's enums without LLDB: on types and values made here in the shapes that LLDB showed in the trials
of ADR 0371. `python3 -I -B -m unittest discover -s` this directory runs them."""
import contextlib
import io
import sys
import types
import unittest

import oso_rust_enums as ours

NOT = "not known"


class Kind:
    def __init__(self, name, size, fields=(), pointer=False):
        self.name, self.size, self.fields, self.pointer = name, size, list(fields), pointer
    def GetName(self): return self.name
    def GetByteSize(self): return self.size
    def IsPointerType(self): return self.pointer
    def IsReferenceType(self): return False
    def GetNumberOfFields(self): return len(self.fields)
    def GetFieldAtIndex(self, at): return Field(*self.fields[at])


class Field:
    def __init__(self, name, offset, kind): self.name, self.offset, self.kind = name, offset, kind
    def GetName(self): return self.name
    def GetOffsetInBytes(self): return self.offset
    def GetType(self): return self.kind


class Data:
    def __init__(self, raw): self.raw = raw
    def IsValid(self): return self.raw is not None
    def GetByteSize(self): return len(self.raw)
    def read(size):
        return lambda self, why, at: int.from_bytes(self.raw[at:at + size], "little")
    GetUnsignedInt8, GetUnsignedInt16, GetUnsignedInt32, GetUnsignedInt64 = read(1), read(2), read(4), read(8)


class Value:
    def __init__(self, name, kind, memory, at): self.name, self.kind, self.memory, self.at = name, kind, memory, at
    def IsValid(self): return True
    def GetName(self): return self.name
    def GetType(self): return self.kind
    def GetByteSize(self): return self.kind.size
    def GetLoadAddress(self): return 0x1000 + self.at
    def GetNonSyntheticValue(self): return self
    def GetSyntheticValue(self): return self
    def GetData(self): return Data(self.memory and self.memory[self.at:self.at + self.kind.size])
    def GetNumChildren(self): return len(self.kind.fields)
    def GetChildAtIndex(self, at):
        name, offset, kind = self.kind.fields[at]
        return Value(name, kind, self.memory, self.at + offset)
    def GetChildMemberWithName(self, name):
        for at, field in enumerate(self.kind.fields):
            if field[0] == name:
                return self.GetChildAtIndex(at)
        return types.SimpleNamespace(IsValid=lambda: False)


U8, U32, U64 = Kind("unsigned char", 1), Kind("unsigned int", 4), Kind("unsigned long", 8)
CAP = Kind("core::num::niche_types::UsizeNoHighBit", 8, [("__0", 0, U64)])
POINTER = Kind("int *", 8, pointer=True)
STRING = Kind("alloc::string::String", 24, [("vec", 0, Kind("Vec", 24, [("cap", 0, CAP), ("ptr", 8, POINTER), ("len", 16, U64)]))])


def enum(size, tag, variants, tag_at=0):
    """variants: (name, number or None, its value's type)."""
    parts = []
    for name, number, kind in variants:
        fields = [] if number is None else [("$discr$", tag_at, tag)]
        cut = "" if number is None else str(number & 0xFFFFFFFF)
        parts.append((f"$variant${cut}", 0, Kind(f"p::E::p::E$Inner::{name}$Variant", size, fields + [("value", 0, kind)])))
    return Kind("p::E", size, [("$variants$", 0, Kind("p::E$Inner", size, parts))])


def shown(kind, *words, size=8):
    memory = b"".join(word.to_bytes(size, "little") for word in words).ljust(kind.size, b"\0")
    variant, _ = ours.look(Value("v", kind, memory, 0))
    return ours.name_of(variant) if variant else NOT


HIGH, EMPTY = 1 << 63, Kind("p::Dot", 0)


def some(kind, number=0):
    return enum(kind.size, U64, [("None", number, EMPTY), ("Some", None, Kind("Some", kind.size, [("__0", 0, kind)]))])


text, pointer, nonzero = some(STRING, HIGH), some(POINTER), some(Kind("NonZero<u64>", 8, [("__0", 0, U64)]))
shape = enum(32, U64, [("Dot", HIGH, EMPTY), ("Circle", HIGH + 1, EMPTY), ("Named", None, Kind("Named", 32, [("name", 0, STRING)]))])
wide = enum(16, U64, [("A", 1, EMPTY), ("B", (1 << 32) + 1, EMPTY), ("Alone", 5, EMPTY)])
narrow = enum(8, U32, [("Minus", 0xFFFFFFFF, EMPTY), ("Zero", 0, EMPTY)])
close = enum(24, U64, [("X", HIGH, EMPTY), ("Y", None, Kind("Y", 24, [("__0", 0, some(STRING, HIGH + (1 << 32)))]))])
CASES = (
    (text, (HIGH,), "None"), (text, (0, 1, 0), "Some"), (text, (4, 1, 4), "Some"),
    (pointer, (0,), "None"), (pointer, (0x7F00000000,), "Some"), (pointer, (0x16FDFF228,), "Some"),
    (nonzero, (0,), NOT), (nonzero, (7,), "Some"), (nonzero, (1 << 32,), NOT),
    (shape, (HIGH,), "Dot"), (shape, (HIGH + 1,), "Circle"), (shape, (0, 1, 0), "Named"), (shape, (1, 1, 1), "Named"),
    (some(shape, HIGH + 2), (HIGH + 2,), "None"), (some(shape, HIGH + 2), (HIGH,), "Some"), (some(shape, HIGH + 2), (2, 1, 0), "Some"),
    (wide, (1,), NOT), (wide, ((1 << 32) + 1,), NOT), (wide, (5,), "Alone"), (wide, (9,), NOT),
    (narrow, (0xFFFFFFFF,), "Minus"), (narrow, (0,), "Zero"), (narrow, (3,), NOT),
    (close, (HIGH,), NOT),
    (enum(1, U8, [("Only", None, U8)]), (0,), "Only"),
    (Kind("p::E", 8, [("another", 0, U64)]), (0,), NOT), (U64, (0,), NOT),
)


class Formatter(unittest.TestCase):
    def setUp(self):
        sys.modules["lldb"] = types.SimpleNamespace(SBError=lambda: types.SimpleNamespace(Success=lambda: True))
        self.addCleanup(sys.modules.pop, "lldb")

    def test_a_variant_is_named_only_where_it_is_sure(self):
        for kind, words, wanted in CASES:
            with self.subTest(kind=kind.name, words=words):
                self.assertEqual(shown(kind, *words), wanted)

    def test_memory_that_cannot_be_read_is_no_variant(self):
        self.assertEqual(ours.look(Value("v", text, None, 0)), (None, ["None", "Some"]))

    def test_a_part_s_number_is_read_from_its_name(self):
        names = ("$variant$7", "$variant$", "$variant$-1", "$variant$-", "x", None)
        self.assertEqual([ours.number_of(name) for name in names], [7, "", -1, None, None, None])

    def test_a_number_below_zero_fits_its_tag(self):
        self.assertEqual(ours.decide(0xFFFFFFFF, 4, [-1, 0], False, ours.OTHER, []), 0)
        self.assertIsNone(ours.decide(0xFFFFFFFF, 4, [255, 0], False, ours.OTHER, []), "named otherwise than it is held")


class Place(unittest.TestCase):
    """What the script does as LLDB loads it, with a stand-in for the toolchain's module."""

    def load(self, **names):
        module = types.SimpleNamespace(**names)
        sys.modules["lldb_lookup"] = module
        self.addCleanup(sys.modules.pop, "lldb_lookup")
        ran, said = [], io.StringIO()
        with contextlib.redirect_stdout(said):
            getattr(ours, "__lldb_init_module")(types.SimpleNamespace(HandleCommand=ran.append), {})
        return module, ran, said.getvalue()

    def test_it_takes_the_place_of_the_toolchain_s(self):
        module, ran, said = self.load(ClangEncodedEnumProvider=1, ClangEncodedEnumSummaryProvider=2, synthetic_lookup=3)
        self.assertIs(module.ClangEncodedEnumProvider, ours.Enum)
        self.assertIs(module.ClangEncodedEnumSummaryProvider, ours.summary)
        self.assertEqual((ran, said), ([], ""))

    def test_without_that_place_no_rust_formatter_is_used(self):
        _, ran, said = self.load(ClangEncodedEnumProvider=1, synthetic_lookup=3)
        self.assertEqual(ran, ["type category disable Rust"])
        self.assertIn("are not used", said)


if __name__ == "__main__":
    unittest.main()
