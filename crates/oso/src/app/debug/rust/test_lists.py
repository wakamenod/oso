"""oso's text for Rust's lists and strings without LLDB: on a memory made here, with values in the shapes that the toolchain's
formatters read. `python3 -I -B -m unittest discover -s` this directory runs them."""
import sys
import types
import unittest
import unittest.mock

import oso_rust_enums as ours

LETTER, UNSIGNED, SIGNED, C_CHAR = range(1, 5)
NOWHERE = (1 << 64) - 1
MAX = (1 << 64) - 1


class Memory:
    """Bytes by their address. It counts what is read, and refuses what is not there."""

    def __init__(self): self.held, self.next, self.read, self.longest, self.items = {}, 0x10000, 0, 0, 0

    def put(self, raw):
        start, self.next = self.next, self.next + len(raw) + 64 & ~15
        self.held.update((start + at, byte) for at, byte in enumerate(raw))
        return start

    def get(self, start, length):
        if length > 1 << 20:
            raise MemoryError(length)
        self.read, self.longest = self.read + 1, max(self.longest, length)
        if any(start + at not in self.held for at in range(length)):
            return None
        return bytes(self.held[start + at] for at in range(length))

    def ReadMemory(self, start, length, why):
        data = self.get(start, length)
        why.good = data is not None
        return data


class Why:
    good = True
    def Success(self): return self.good


class Kind:
    def __init__(self, name, size, fields=(), basic=0, item=None, to=None, shows=None):
        self.name, self.size, self.fields, self.basic, self.item, self.to = name, size, list(fields), basic, item, to
        self.shows = shows  # What LLDB shows a value of it as, from its number.
    def GetName(self): return self.name
    def GetByteSize(self): return self.size
    def GetBasicType(self): return self.basic
    def IsValid(self): return True
    def IsArrayType(self): return self.name.endswith("]") and not self.name.startswith("&")
    def GetArrayElementType(self): return self.item
    def GetTemplateArgumentType(self, _at): return self.item or types.SimpleNamespace(IsValid=lambda: False)
    def IsPointerType(self): return self.to is not None
    def IsReferenceType(self): return False
    def GetPointeeType(self): return self.to
    def GetNumberOfFields(self): return len(self.fields)
    def GetFieldAtIndex(self, at):
        name, offset, kind = self.fields[at]
        return types.SimpleNamespace(GetName=lambda: name, GetOffsetInBytes=lambda: offset, GetType=lambda: kind)


class Data:
    def __init__(self, raw): self.raw = raw
    def IsValid(self): return self.raw is not None
    def GetByteSize(self): return len(self.raw)
    def number(size): return lambda self, why, at: int.from_bytes(self.raw[at:at + size], "little")
    GetUnsignedInt8, GetUnsignedInt16, GetUnsignedInt32, GetUnsignedInt64 = number(1), number(2), number(4), number(8)


class Value:
    def __init__(self, memory, kind, at, name="v"): self.memory, self.kind, self.at, self.name = memory, kind, at, name
    def IsValid(self): return True
    def GetName(self): return self.name
    def GetType(self): return self.kind
    def GetByteSize(self): return self.kind.size
    def GetLoadAddress(self): return self.at
    def GetNonSyntheticValue(self): return self
    def GetSyntheticValue(self): return self
    def GetProcess(self): return self.memory
    def GetData(self): return Data(self.memory.get(self.at, self.kind.size))
    def number(self): return int.from_bytes(self.memory.get(self.at, self.kind.size) or b"", "little")
    def Dereference(self): return Value(self.memory, self.kind.to, self.number())
    def CreateValueFromAddress(self, name, at, kind):
        self.memory.items += 1
        return Value(self.memory, kind, at, name)
    def GetNumChildren(self): return len(self.kind.fields)
    def GetChildAtIndex(self, at):
        name, offset, kind = self.kind.fields[at]
        return Value(self.memory, kind, self.at + offset, name)
    def GetChildMemberWithName(self, name):
        for at, field in enumerate(self.kind.fields):
            if field[0] == name:
                return self.GetChildAtIndex(at)
        return types.SimpleNamespace(IsValid=lambda: False)
    def GetValue(self): return self.kind.shows and self.kind.shows(self.number())
    def GetSummary(self):
        """As LLDB finds the text for a type, or for the one that a pointer leads to."""
        kind = self.kind.to or self.kind
        if ours.is_enum(kind, {}):
            return ours.summary(self, {})
        if ours.STRING.fullmatch(kind.name):
            return ours.string_text(self, {})
        if ours.is_array(kind, {}) or ours.LIST.fullmatch(kind.name) or "HashMap" in kind.name:
            return ours.list_text(self, {})
        return "(" + ", ".join(self.GetChildAtIndex(at).GetSummary() or self.GetChildAtIndex(at).GetValue()
                               for at in range(len(kind.fields))) + ")" if kind.name.startswith("(") else None


U8, I8, CHAR = (Kind(name, size, basic=basic) for name, size, basic in (
    ("unsigned char", 1, UNSIGNED), ("signed char", 1, SIGNED), ("char32_t", 4, LETTER)))
I32, USIZE = Kind("int", 4, shows=str), Kind("unsigned long", 8, shows=str)
POINT, NOTHING = Kind("p::Point", 8, [("x", 0, I32), ("y", 4, I32)]), Kind("p::Nothing", 0)
CAPACITY = Kind("core::num::niche_types::UsizeNoHighBit", 8, [("__0", 0, USIZE)])
UNIQUE = Kind("Unique<u8>", 8, [("pointer", 0, Kind("NonNull<u8>", 8, [("pointer", 0, Kind("unsigned char *", 8, to=U8))]))])
INNER = Kind("RawVecInner", 16, [("cap", 0, CAPACITY), ("ptr", 8, UNIQUE)])
BUFFER = Kind("RawVec", 16, [("inner", 0, INNER)])


def vec(item): return Kind(f"alloc::vec::Vec<{item.name}, alloc::alloc::Global>", 24, [("buf", 0, BUFFER), ("len", 16, USIZE)], item=item)
def ring(item):
    fields = [("head", 0, USIZE), ("len", 8, USIZE), ("buf", 16, BUFFER)]
    return Kind(f"alloc::collections::vec_deque::VecDeque<{item.name}, alloc::alloc::Global>", 32, fields, item=item)
def to(kind): return Kind(f"{kind.name} *", 8, to=kind, shows=hex)
def part(item, name): return Kind(name, 16, [("data_ptr", 0, to(item)), ("length", 8, USIZE)])
def slice_of(item): return part(item, f"&[{item.name}]")
def array(item, count): return Kind(f"{item.name}[{count}]", item.size * count, item=item)
def words(*numbers, size=8): return b"".join((number & (1 << 8 * size) - 1).to_bytes(size, "little") for number in numbers)
def option(kind, none):
    size = kind.size
    some = Kind("p::Option::Some$Variant", size, [("value", 0, Kind("Some", size, [("__0", 0, kind)]))])
    other = Kind("p::Option::None$Variant", size, [("$discr$", 0, USIZE), ("value", 0, NOTHING)])
    return Kind("p::Option", size, [("$variants$", 0, Kind("U", size, [("$variant$", 0, some), (f"$variant${none}", 0, other)]))])


# As rustc 1.96 writes them: `Path` ends in bytes, so it has no size of its own.
OS_STRING = Kind("std::ffi::os_str::OsString", 24, [("inner", 0, Kind("std::sys::os_str::bytes::Buf", 24, [("inner", 0, vec(U8))]))])
PATH_BUF = Kind("std::path::PathBuf", 24, [("inner", 0, OS_STRING)])
PATH = part(Kind("std::path::Path", 0, [("inner", 0, Kind("std::ffi::os_str::OsStr", 0))]), "&std::path::Path")
STRING, STR, HIGH = Kind("alloc::string::String", 24, [("vec", 0, vec(U8))]), part(U8, "&str"), 1 << 63


class Lists(unittest.TestCase):
    def setUp(self):
        sys.modules["lldb"] = types.SimpleNamespace(
            SBError=Why, eBasicTypeChar32=LETTER, eBasicTypeUnsignedChar=UNSIGNED, eBasicTypeSignedChar=SIGNED, eBasicTypeChar=C_CHAR)
        fields = lambda value, _dict: "(" + ", ".join(
            value.GetChildAtIndex(at).GetSummary() or value.GetChildAtIndex(at).GetValue() for at in range(value.GetNumChildren())) + ")"
        sys.modules["lldb_providers"] = types.SimpleNamespace(
            SizeSummaryProvider=lambda value, _dict: f"theirs={value.GetNumChildren()}", TupleSummaryProvider=fields, StructSummaryProvider=fields)
        self.addCleanup(sys.modules.pop, "lldb")
        self.addCleanup(sys.modules.pop, "lldb_providers")
        self.memory = Memory()

    def shows(self, kind, raw): return Value(self.memory, kind, self.memory.put(raw)).GetSummary()
    def held(self, raw, count, more=0): return words(count + more, self.memory.put(raw) if raw else 8, count)
    def ints(self, *numbers): return self.held(words(*numbers, size=4), len(numbers))
    def text(self, text): return self.held(text.encode(), len(text.encode()))

    def string(self, kind, text):
        """What a variable of `kind`, a string or a path, holds for `text`."""
        raw = text.encode()
        return words(self.memory.put(raw), len(raw)) if kind in (STR, PATH) else self.text(text)

    def test_a_zero_byte_in_a_string_is_written_out_and_ends_nothing(self):
        for kind in (STRING, STR, OS_STRING, PATH_BUF, PATH):
            for held, shown in (("a\0b", r'"a\0b"'), ("\0", r'"\0"'), ("tea\0\0", r'"tea\0\0"')):
                self.assertEqual(self.shows(kind, self.string(kind, held)), shown)
            long = self.shows(kind, self.string(kind, "\0" + "x" * 5000))
            self.assertEqual(long, r'"\0' + "x" * 3999 + '\u2026"')
        two = self.held(self.text("a\0b") + self.text("tea"), 2)
        self.assertEqual(self.shows(vec(STRING), two), r'size=2  ["a\0b", "tea"]')

    def test_each_kind_of_list_shows_its_length_and_its_first_items(self):
        at = self.memory.put(words(1, 2, 3, size=4))
        self.assertEqual(self.shows(vec(I32), self.ints(1, 2, 3)), "size=3  [1, 2, 3]")
        self.assertEqual(self.shows(slice_of(I32), words(at, 3)), "size=3  [1, 2, 3]")
        self.assertEqual(self.shows(array(I32, 3), words(1, 2, 3, size=4)), "size=3  [1, 2, 3]")
        around = self.memory.put(words(2, 3, 9, 1, size=4))  # It begins at the last place, and goes on at the first.
        self.assertEqual(self.shows(ring(I32), words(3, 3, 4, around)), "size=3  [1, 2, 3]")
        self.assertEqual(self.shows(to(vec(I32)), words(self.memory.put(self.ints(4)))), "size=1  [4]")

    def test_an_empty_one_has_its_size_alone(self):
        for kind, raw in ((vec(I32), words(0, 4, 0)), (vec(I32), self.held(words(1, size=4), 0, 1)), (slice_of(I32), words(4, 0)),
                          (ring(I32), words(0, 0, 0, 4))):
            self.assertEqual(self.shows(kind, raw), "size=0")

    def test_numbers_letters_and_strings_show_as_rust_writes_them(self):
        self.assertEqual(self.shows(vec(U8), self.held(bytes((1, 2, 255)), 3)), "size=3  [1, 2, 255]")
        self.assertEqual(self.shows(vec(I8), self.held(bytes((1, 255)), 2)), "size=2  [1, -1]")
        self.assertEqual(self.shows(array(CHAR, 2), words(ord("a"), ord("é"), size=4)), "size=2  ['a', 'é']")
        self.assertEqual(self.shows(array(CHAR, 1), words(0x110000, size=4)), "size=1  [not known]")
        two = self.held(self.text("tea") + self.text("a long name for a cup of tea"), 2)
        self.assertEqual(self.shows(vec(STRING), two), 'size=2  ["tea", "a long name for a cup\u2026"]')
        at = self.memory.put(b"cup")
        self.assertEqual(self.shows(vec(STR), self.held(words(at, 3), 1)), 'size=1  ["cup"]')

    def test_enums_tuples_and_pointers_show_as_they_do_by_themselves(self):
        some = option(STRING, HIGH)
        self.assertEqual(self.shows(vec(some), self.held(self.text("tea") + words(HIGH, 0, 0), 2)), 'size=2  [Some("tea"), None]')
        pair = Kind("(int, int)", 8, [("__0", 0, I32), ("__1", 4, I32)])
        self.assertEqual(self.shows(vec(pair), self.held(words(1, 2, size=4), 1)), "size=1  [(1, 2)]")
        self.assertEqual(self.shows(vec(to(I32)), self.held(words(0x1000), 1)), "size=1  [0x1000]")

    def test_items_with_no_text_of_their_own_are_left_out(self):
        self.assertEqual(self.shows(vec(POINT), self.ints(1, 2, 3, 4)[:16] + words(2)), "size=2")
        self.assertEqual(self.shows(vec(NOTHING), words(0, 1, 5)), "size=5")
        self.assertEqual(self.shows(vec(vec(POINT)), self.held(self.held(words(1, 2, size=4), 1), 1)), "size=1")

    def test_lists_in_lists_stop_at_the_third(self):
        two = self.held(self.ints(1, 2) + self.ints(3) + words(0, 4, 0), 3)
        self.assertEqual(self.shows(vec(vec(I32)), two), "size=3  [[1, 2], [3], []]")
        three = self.held(self.held(self.ints(1, 2), 1), 1)
        self.assertEqual(self.shows(vec(vec(vec(I32))), three), "size=1  [[[\u2026]]]")

    def test_a_long_one_is_cut_and_costs_what_a_short_one_does(self):
        raw = words(*range(1000), size=4)
        short = self.held(raw[:36], 9)
        self.assertEqual(self.shows(vec(I32), short), "size=9  [0, 1, 2, 3, 4, 5, 6, 7, \u2026]")
        cost, self.memory.read = self.memory.read, 0
        self.assertEqual(self.shows(vec(I32), self.held(raw, 1000)), "size=1000  [0, 1, 2, 3, 4, 5, 6, 7, \u2026]")
        self.assertEqual(self.memory.read, cost)
        many = self.shows(vec(STRING), self.held(b"".join(self.text(f"a long name for the cup {at}") for at in range(5)), 5))
        self.assertLessEqual(len(many.split("  ")[1]), ours.ROW)
        self.assertEqual(many.count("cup"), 0)
        self.assertTrue(many.endswith(", \u2026]"), many)

    def test_a_list_not_set_yet_is_not_known_and_nothing_is_read_by_its_length(self):
        at = self.memory.put(words(1, 2, size=4))
        for name, cap, start, length in (
                ("no pointer", 2, 0, 2), ("above its capacity", 1, at, 2), ("too many bytes", MAX >> 1, at, 2),
                ("no memory there", 2, 0x20, 2), ("its end is nowhere", 1 << 40, at, 1 << 40), ("not at a number's place", 2, at + 1, 1),
                ("all ones", MAX, MAX, MAX), ("empty and no pointer", 0, 0, 0)):
            with self.subTest(name):
                self.memory.longest = 0
                self.assertEqual(self.shows(vec(I32), words(cap, start, length)), "not known")
                self.assertLessEqual(self.memory.longest, 24)
        shorter = self.memory.put(words(*range(9), size=4))
        self.assertEqual(self.shows(vec(I32), words(1000, shorter, 1000)), "not known", "the items shown are there, the last is not")
        self.assertEqual(self.shows(ring(I32), words(5, 1, 2, at)), "not known", "it begins behind its end")
        self.assertEqual(self.shows(slice_of(I32), words(at, 1 << 40)), "not known")
        self.assertEqual(self.shows(to(vec(I32)), words(0x20)), "not known")
        inner = self.held(self.ints(1) + words(1, 0, 1), 2)
        self.assertEqual(self.shows(vec(vec(I32)), inner), "size=2  [[1], not known]")

    def test_an_array_that_cannot_be_read_has_its_size(self):
        self.assertEqual(Value(self.memory, array(I32, 3), NOWHERE).GetSummary(), "size=3")

    def test_a_string_is_checked_as_a_list_is(self):
        self.assertEqual(self.shows(STRING, self.text("héllo")), '"héllo"')
        self.assertEqual(self.shows(STRING, words(0, 1, 0)), '""')
        self.assertEqual(self.shows(STR, words(self.memory.put(b"cup"), 3)), '"cup"')
        at = self.memory.put(b"cup")
        for cap, start, length in ((3, 0, 3), (2, at, 3), (MAX, MAX, MAX), (1 << 40, at, 1 << 40)):
            self.assertEqual(self.shows(STRING, words(cap, start, length)), "not known")
            self.assertEqual(self.shows(STR, words(start, max(length, 1 << 40))), "not known")
        long = self.shows(STRING, self.text("é" * 3001 + "x"))
        self.assertEqual(long, '"' + "é" * 2000 + '\u2026"')
        cut = self.shows(STRING, self.text("x" + "é" * 3000))
        self.assertEqual(cut, '"x' + "é" * 1999 + '\u2026"', "no half letter")
        self.assertEqual(self.memory.longest, ours.TEXT)

    def test_a_path_is_checked_as_a_string_is(self):
        at = self.memory.put("/tmp/é".encode())
        for kind in (OS_STRING, PATH_BUF):
            self.assertEqual(self.shows(kind, self.text("/tmp/é")), '"/tmp/é"')
            self.assertEqual(self.shows(to(kind), words(self.memory.put(self.text("/tmp/é")))), '"/tmp/é"')
            self.assertEqual(self.shows(kind, words(0, 1, 0)), '""')
            for cap, start, length in ((7, 0, 7), (6, at, 7), (MAX, MAX, MAX), (1 << 40, at, 1 << 40)):
                self.assertEqual(self.shows(kind, words(cap, start, length)), "not known")
        self.assertEqual(self.shows(PATH, words(at, 7)), '"/tmp/é"')
        self.assertEqual(self.shows(PATH, words(at, 0)), '""')
        for start, length in ((0, 7), (at, 1 << 40), (MAX, MAX)):
            self.assertEqual(self.shows(PATH, words(start, length)), "not known")
        self.assertEqual(self.shows(PATH_BUF, self.text("x" * 5000)), '"' + "x" * ours.TEXT + '\u2026"')
        two = self.held(self.text("a") + self.text("/a/long/name/for/a/cup/of/tea"), 2)
        self.assertEqual(self.shows(vec(PATH_BUF), two), 'size=2  ["a", "/a/long/name/for/a/cu\u2026"]')
        self.assertLessEqual(self.memory.longest, ours.TEXT)
        odd = Kind("std::path::PathBuf", 24, [("held", 0, vec(U8))])
        self.assertEqual(self.shows(odd, self.text("a")), "not known")

    def test_a_type_that_only_looks_like_one_and_a_map_keep_theirs(self):
        self.assertEqual(self.shows(Kind("std::collections::hash::map::HashMap<a, b>", 8, [("base", 0, USIZE)]), words(1)), "theirs=1")
        own = Kind("p::Own", 24, vec(I32).fields, item=I32)
        self.assertEqual(self.shows(vec(own), self.held(self.ints(1), 1)), "size=1")
        self.assertIs(ours.is_array(array(Kind("char", 1, basic=C_CHAR), 4), {}), False)
        self.assertIs(ours.is_array(None, {}), False)

    def test_a_chain_and_a_tree_end(self):
        chain = Kind("p::Chain", 16)
        node = Kind("p::Node$Variant", 16, [("value", 0, Kind("Node", 16, [("__0", 0, I32), ("__1", 8, to(chain))]))])
        chain.fields = [("$variants$", 0, Kind("U", 16, [("$variant$", 0, node)]))]
        at = self.memory.next
        self.memory.put(words(7, at))  # It leads to itself.
        text = Value(self.memory, chain, at).GetSummary()
        self.assertEqual(text, "Node(7, " * ours.ENUMS + "Node(\u2026)" + ")" * ours.ENUMS)
        tree = Kind("p::Tree", 24)
        node = Kind("p::Node$Variant", 24, [("value", 0, Kind("Node", 24, [("__0", 0, vec(tree))]))])
        tree.fields = [("$variants$", 0, Kind("U", 24, [("$variant$", 0, node)]))]
        at = self.memory.next
        items = at + 32 * 64
        self.memory.held.update(enumerate(words(8, items, 8), at))
        self.memory.held.update(enumerate(words(8, items, 8) * 8, items))
        for lists in (ours.LISTS, 9):  # Also if lists were shown deeper in one another.
            self.memory.items = 0
            with unittest.mock.patch.object(ours, "LISTS", lists):
                self.assertIn("size=8", Value(self.memory, tree, at).GetSummary())
            self.assertLessEqual(self.memory.items, ours.READS)
        self.assertEqual((ours.now.enums, ours.now.lists), (0, 0))


if __name__ == "__main__":
    unittest.main()
