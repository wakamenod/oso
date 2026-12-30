"""oso's own formatter for Rust's enums, lists and strings in LLDB, in the place of the toolchain's (ADR 0371).

It is loaded after the toolchain's `lldb_lookup.py` and `lldb_commands`. It never guesses: where it is not sure of the variant,
it says "not known" and which ones are possible, and shows no parts.

LLDB names a variant's part `$variant$N`, and N may be cut to its low 32 bits. So a tag of 8 bytes is told by them only
where nothing else fits.

The toolchain gives an enum its text only once LLDB asks for the enum's parts, which it does not while oso has it leave real types
alone (`target.prefer-dynamic-value no-dynamic-values`). So the text is given here, for every type that `is_enum` knows.

A list's text has its first items, as its row opens to raw parts. A variable that the program has not set yet holds anything, so
a length is checked before anything is read: what cannot be right is "not known". The items are read one by one where they lie,
so a long list costs what a short one does.
"""
import re
import threading
from collections import namedtuple

LOW = 0xFFFFFFFF
#: What may lie where the tag is, in the variant that has no number: a capacity, which is never above the largest `isize`;
#: a pointer that is never null; or anything else.
CAPACITY, POINTER, OTHER = "capacity", "pointer", "other"
#: Of a list: the most items shown, the most characters of one and of all, and how many lists are shown in one another.
ITEMS, ITEM, ROW, LISTS = 8, 24, 80, 2
#: The most items read for one row, and how many enums are shown in one another: a tree or a chain has no end of its own.
READS, ENUMS = 64, 6
#: The most bytes read of a string. oso cuts a value at 4 KiB.
TEXT = 4000
UNSURE, MORE = "not known", "\u2026"
#: The toolchain's names for the lists that are shown here, and for strings.
LIST = re.compile(r"alloc::([a-z_]+::)+Vec(Deque)?<.+>|&(mut )?\[.+\]")
STRING = re.compile(r"alloc::([a-z_]+::)+String|&(mut )?(str|std::([a-z_]+::)+Path)|std::([a-z_]+::)+(OsString|PathBuf)")


class Now(threading.local):
    """How deep the text being made is, and how many items it may still read: LLDB calls back in here for its parts."""

    enums, lists, left = 0, 0, READS


now = Now()


def decide(tag, size, numbers, plain, field, inner):
    """Which variant a value is: its place in `numbers`, "plain" for the one without a number, or None for not known.

    tag, size: the tag's value, unsigned, and its bytes. numbers: each numbered variant's N as LLDB names it. plain: whether
    a variant has no number. field: what lies at the tag in that one. inner: the numbers of enums in it whose tag lies there.
    """
    if size not in (1, 2, 4, 8) or tag is None:
        return None
    bits = LOW if size == 8 else (1 << (8 * size)) - 1
    fits = [place for place, number in enumerate(numbers) if (number & bits) == (tag & bits)]
    if not fits:
        return "plain" if plain else None
    if len(fits) > 1:
        return None
    if size < 8 or not plain:
        return fits[0]
    if any((number & bits) == (tag & bits) for number in inner):
        return None
    if field == CAPACITY:
        return fits[0] if tag > (1 << 63) - 1 else "plain"
    if field == POINTER:
        return fits[0] if tag == 0 else "plain"
    return None


def number_of(name):
    """N of `$variant$N`: a number, "" for the variant without one, or None for another name."""
    found = re.fullmatch(r"\$variant\$(-?\d*)", name or "")
    return None if not found or found[1] == "-" else int(found[1]) if found[1] else ""


def name_of(variant):
    """`Named` of the type `…::Named$Variant`."""
    name = (variant.GetType().GetName() or "").rsplit("::", 1)[-1]
    return name[: -len("$Variant")] if name.endswith("$Variant") else None


def unsigned(value):
    """The value as it lies in memory, or None if it cannot be read."""
    import lldb

    why = lldb.SBError()
    data = value.GetNonSyntheticValue().GetData()
    size = value.GetByteSize()
    if not data.IsValid() or size not in (1, 2, 4, 8) or data.GetByteSize() < size:
        return None
    read = {1: data.GetUnsignedInt8, 2: data.GetUnsignedInt16, 4: data.GetUnsignedInt32, 8: data.GetUnsignedInt64}[size]
    number = read(why, 0)
    return number if why.Success() else None


def lies_at(kind, offset, size, depth=0):
    """What lies in the type `kind` at `offset`: a set of the three words above, and the numbers of enums there."""
    fields, numbers = set(), []
    name = kind.GetName() or ""
    if offset == 0 and kind.GetByteSize() == size:
        if name.endswith("::UsizeNoHighBit"):
            return {CAPACITY}, []
        if kind.IsPointerType() or kind.IsReferenceType():
            return {POINTER}, []
    if depth > 24 or kind.GetNumberOfFields() == 0:
        return {OTHER}, []
    is_enum = kind.GetFieldAtIndex(0).GetName() == "$variants$"
    for at in range(kind.GetNumberOfFields()):
        field = kind.GetFieldAtIndex(at)
        start = field.GetOffsetInBytes()
        its = field.GetType()
        if field.GetName() == "$discr$" or not start <= offset < start + its.GetByteSize():
            continue
        if is_enum:
            for one in range(its.GetNumberOfFields()):
                number = number_of(its.GetFieldAtIndex(one).GetName())
                if number is None:
                    fields.add(OTHER)
                elif number != "":
                    numbers.append(number)
        found, more = lies_at(its, offset - start, size, depth + 1)
        fields |= found
        numbers += more
    return fields, numbers


def variant_of(enum):
    """The variant that `enum` is, or None, and the names of those it can be."""
    variants = enum.GetNonSyntheticValue().GetChildAtIndex(0).GetNonSyntheticValue()
    numbered, plain, names, tag = [], [], [], None
    for at in range(variants.GetNumChildren()):
        variant = variants.GetChildAtIndex(at).GetNonSyntheticValue()
        number, name = number_of(variant.GetName()), name_of(variant)
        names.append(name or "?")
        if number is None or name is None:
            return None, names
        discr = variant.GetChildMemberWithName("$discr$")
        if number == "" or not discr.IsValid():
            plain.append(variant)
        else:
            numbered.append((number, variant))
            tag = tag or discr
    if not numbered:
        return (plain[0] if len(plain) == 1 else None), names
    if len(plain) > 1:
        return None, names
    field, inner = OTHER, []
    if plain:
        value = plain[0].GetChildMemberWithName("value")
        offset = tag.GetLoadAddress() - value.GetLoadAddress()
        found, inner = lies_at(value.GetType(), offset, tag.GetByteSize())
        found.discard(OTHER) if inner else None
        field = found.pop() if len(found) == 1 else OTHER
    which = decide(unsigned(tag), tag.GetByteSize(), [number for number, _ in numbered], bool(plain), field, inner)
    if which is None:
        return None, names
    return (plain[0] if which == "plain" else numbered[which][1]), names


def look(enum):
    try:
        return variant_of(enum)
    except Exception:  # A type of another shape than expected: never a variant.
        return None, []


class Enum:
    """The parts of the variant that the value is; none if that is not known."""

    def __init__(self, valobj, _dict):
        self.valobj, self.value = valobj, None
        self.update()

    def update(self):
        variant, _ = look(self.valobj)
        self.value = variant and variant.GetChildMemberWithName("value").GetSyntheticValue()

    def has_children(self):
        return bool(self.value) and self.value.MightHaveChildren()

    def num_children(self):
        return self.value.GetNumChildren() if self.value else 0

    def get_child_index(self, name):
        return self.value.GetIndexOfChildWithName(name) if self.value else -1

    def get_child_at_index(self, index):
        return self.value.GetChildAtIndex(index) if self.value else None


def is_enum(kind, _dict):
    """Whether LLDB built the type `kind` of a Rust enum with variants, from its shape. Another type keeps what it shows."""
    try:
        return kind.GetNumberOfFields() == 1 and kind.GetFieldAtIndex(0).GetName() == "$variants$"
    except Exception:
        return False


def summary(valobj, internal):
    """The text of an enum, or of the one that a pointer leads to: LLDB asks for `&Shape` and `Box<Shape>` here too. It is
    always a text, as LLDB writes Python's `None` out, which would read as a variant.
    """
    import lldb_providers

    try:
        if valobj.GetType().IsPointerType():
            valobj = valobj.Dereference()
    except Exception:
        return UNSURE
    variant, names = look(valobj)
    if variant is None:
        names = names[:8] + (["\u2026"] if len(names) > 8 else [])
        of = ", ".join(names[:-1]) + " or " + names[-1] if len(names) > 1 else "".join(names)
        return f"{UNSURE}: {of}" if of else UNSURE
    name = name_of(variant)
    if not now.enums and not now.lists:
        now.left = READS
    now.enums += 1
    try:
        # The variant's own value, so that it is the same whether LLDB gave `valobj` with a formatter's parts or raw.
        value = variant.GetChildMemberWithName("value").GetSyntheticValue()
        if value.GetNumChildren() == 0:
            return name
        if now.enums > ENUMS:
            return f"{name}({MORE})"
        parts = value.GetChildAtIndex(0).name in ("0", "__0")
        words = lldb_providers.TupleSummaryProvider if parts else lldb_providers.StructSummaryProvider
        return name + words(value, internal)
    except Exception:  # The variant is sure, and its parts cannot be told.
        return name
    finally:
        now.enums -= 1


#: Items of `size` bytes and type `kind` from `start` on, in a ring that begins at `head`. A number that cannot be read is None.
Run = namedtuple("Run", "start length capacity head kind size")


def child(value, *names):
    """The part of `value` that `names` lead to, raw, or None if it has another shape."""
    for name in names:
        value = value.GetNonSyntheticValue().GetChildMemberWithName(name)
        if not value.IsValid():
            return None
    return value.GetNonSyntheticValue()


def number(value):
    """The number or address that `value` is, in whatever types it is wrapped."""
    for _ in range(8):
        if value.GetType().GetNumberOfFields() == 0:
            break
        value = value.GetChildAtIndex(0).GetNonSyntheticValue()
    return unsigned(value)


def run_of(value):
    """Where the items of the list `value` lie, or None if it has a shape that is not known here."""
    kind = value.GetType()
    if kind.IsArrayType():
        item = kind.GetArrayElementType()
        size = item.GetByteSize()
        if not size:
            return None
        length = kind.GetByteSize() // size
        return Run(value.GetLoadAddress(), length, length, 0, item, size)
    start, length = child(value, "data_ptr"), child(value, "length")
    if start and length:
        item, length = start.GetType().GetPointeeType(), number(length)
        return Run(number(start), length, length, 0, item, item.GetByteSize())
    buffer = child(value, "buf", "inner") or child(value, "buf")
    start, capacity = buffer and child(buffer, "ptr"), buffer and child(buffer, "cap")
    length, head, item = child(value, "len"), child(value, "head"), kind.GetTemplateArgumentType(0)
    if not (start and capacity and length and item.IsValid()):
        return None
    return Run(number(start), number(length), number(capacity), number(head) if head else 0, item, item.GetByteSize())


def address(run, at):
    return run.start + (run.head + at) % run.capacity * run.size


def read(process, start, length):
    """The bytes there, or None."""
    import lldb

    why = lldb.SBError()
    data = process.ReadMemory(start, length, why)
    return data if why.Success() and data and len(data) == length else None


def can_be(run, process):
    """Whether the list can be one that the program has set. It reads single bytes only, whatever the length says."""
    if None in run:
        return False
    if run.size == 0:  # Items without bytes: there is no memory, and no capacity.
        return True
    if run.length > run.capacity or run.capacity * run.size > (1 << 63) - 1 or not 0 <= run.head < max(run.capacity, 1):
        return False
    single = run.kind.GetNumberOfFields() == 0 and not run.kind.IsArrayType() and run.size in (2, 4, 8)
    if run.start == 0 or single and run.start % run.size:
        return False
    if run.length == 0:
        return True
    for at in {0, min(run.length, ITEMS) - 1, run.length - 1}:
        first = address(run, at)
        if read(process, first, 1) is None or read(process, first + run.size - 1, 1) is None:
            return False
    return True


def cut(text):
    """An item's text, no longer than `ITEM`."""
    if len(text) <= ITEM:
        return text
    return text[: ITEM - 2] + MORE + '"' if text[0] == text[-1] == '"' else text[: ITEM - 1] + MORE


def text_of(item):
    """The text of an item, or None if it has none of its own."""
    import lldb

    kind = item.GetType()
    basic, name = kind.GetBasicType(), kind.GetName() or ""
    if basic in (lldb.eBasicTypeUnsignedChar, lldb.eBasicTypeSignedChar):  # LLDB shows Rust's bytes as characters.
        byte = unsigned(item)
        return UNSURE if byte is None else str(byte - 256 if basic == lldb.eBasicTypeSignedChar and byte > 127 else byte)
    if basic == lldb.eBasicTypeChar32:
        letter = unsigned(item)
        return UNSURE if letter is None or letter > 0x10FFFF else repr(chr(letter))
    if is_enum(kind, {}):
        return summary(item, {})
    if STRING.fullmatch(name):
        return string(item, 4 * ITEM)
    if kind.IsArrayType() or LIST.fullmatch(name):
        run = run_of(item)
        if run:
            return first_items(item, run, ITEM) if can_be(run, item.GetProcess()) else UNSURE
    return item.GetSummary() or item.GetValue()


def first_items(value, run, room):
    """`[1, 2, 3]`, or None if the items have no text of their own."""
    if run.length == 0:
        return "[]"
    if run.size == 0:
        return None
    if now.lists >= LISTS:
        return f"[{MORE}]"
    if not now.enums and not now.lists:
        now.left = READS
    now.lists += 1
    try:
        words, used = [], 2
        while len(words) < min(run.length, ITEMS) and now.left > 0:
            now.left -= 1
            at = len(words)
            word = text_of(value.CreateValueFromAddress(f"[{at}]", address(run, at), run.kind))
            if word is None:
                return None
            word = cut(word)
            used += len(word) + 2
            if words and used + len(MORE) > room:
                break
            words.append(word)
        return "[" + ", ".join(words + [MORE] * (len(words) < run.length)) + "]"
    finally:
        now.lists -= 1


def list_text(valobj, internal):
    """`size=3  [1, 2, 3]` for a list, or for the one that a pointer leads to. What is no list known here, such as a map, keeps
    the toolchain's text."""
    import lldb_providers

    try:
        value = valobj.Dereference() if valobj.GetType().IsPointerType() else valobj
        value = value.GetNonSyntheticValue()
        run = run_of(value)
        if run and not can_be(run, value.GetProcess()):  # An array's length is its type's, and so always right.
            return f"size={run.length}" if value.GetType().IsArrayType() else UNSURE
    except Exception:
        run = None
    if not run:
        return lldb_providers.SizeSummaryProvider(valobj, internal)
    try:
        items = first_items(value, run, ROW) if run.length else None
    except Exception:  # The length is sure, and the items cannot be told.
        items = None
    return f"size={run.length}" + (f"  {items}" if items else "")


def bytes_of(value):
    """Where the bytes of a string or a path lie, or None if it has a shape that is not known here."""
    value = value.GetNonSyntheticValue()
    for _ in range(4):  # A `PathBuf` has an `OsString`, and that a buffer with the `Vec`, each by the name `inner`.
        value = child(value, "vec") or child(value, "inner") or value
    run = run_of(value)
    return run and run._replace(size=1)  # `&Path` leads to a type that has no size of its own.


def string(value, most):
    """The text of a string or a path, at most `most` bytes of it."""
    try:
        value = value.Dereference() if value.GetType().IsPointerType() else value
        run, process = bytes_of(value), value.GetProcess()
        if not run or not can_be(run, process):
            return UNSURE
        held = read(process, run.start, min(run.length, most)) if run.length else b""
        if held is None:
            return UNSURE
    except Exception:
        return UNSURE
    whole = run.length <= most
    text = held.decode("utf8", "replace")
    text = text if whole else text.rstrip("\ufffd") + MORE
    return '"' + text.replace("\0", "\\0") + '"'  # Else LLDB may end the text there.


def string_text(valobj, _dict):
    return string(valobj, TEXT)


def is_array(kind, _dict):
    """Whether `kind` is an array, of anything but C's `char`: LLDB shows that one as text."""
    import lldb

    try:
        return bool(kind.IsArrayType()) and kind.GetArrayElementType().GetBasicType() != lldb.eBasicTypeChar
    except Exception:
        return False


def give_text(debugger):
    """Has LLDB show `summary` for each type that `is_enum` knows, and `list_text` for arrays, which have no text of the
    toolchain's; whether it can."""
    import lldb

    try:
        rust, given = debugger.GetCategory("Rust"), []
        for knows, tells in ((is_enum, summary), (is_array, list_text)):
            of = lldb.SBTypeNameSpecifier(f"{__name__}.{knows.__name__}", lldb.eFormatterMatchCallback)
            given.append(rust.AddTypeSummary(of, lldb.SBTypeSummary.CreateWithFunctionName(f"{__name__}.{tells.__name__}")))
        return all(given)
    except Exception:  # An LLDB that has no such way.
        return False


def __lldb_init_module(debugger, _dict):
    """Takes the place of the toolchain's; without that place no Rust formatter is used, as its enums can be wrong."""
    import lldb_lookup

    for name in ("ClangEncodedEnumProvider", "ClangEncodedEnumSummaryProvider", "synthetic_lookup"):
        if not hasattr(lldb_lookup, name):
            debugger.HandleCommand("type category disable Rust")
            print("oso: these Rust formatters are not known, and are not used")
            return
    lldb_lookup.ClangEncodedEnumProvider = Enum
    lldb_lookup.ClangEncodedEnumSummaryProvider = summary
    # LLDB looks these up by name when it first shows such a value, which is after this.
    texts = dict(SizeSummaryProvider=list_text)
    for kind in ("String", "Str", "OsString", "PathBuf", "Path"):
        texts[f"Std{kind}SummaryProvider"] = string_text
    for name, ours in texts.items():
        if hasattr(lldb_lookup, name):
            setattr(lldb_lookup, name, ours)
    if not give_text(debugger):
        print("oso: this LLDB shows Rust's enums and arrays as raw values")
