"""oso's own formatter for Rust's enums in LLDB, in the place of the toolchain's (ADR 0371).

It is loaded after the toolchain's `lldb_lookup.py` and `lldb_commands`. It never guesses: where it is not sure of the variant,
it says "not known" and which ones are possible, and shows no parts.

LLDB names a variant's part `$variant$N`, and N may be cut to its low 32 bits. So a tag of 8 bytes is told by them only
where nothing else fits.

The toolchain gives an enum its text only once LLDB asks for the enum's parts, which it does not while oso has it leave real types
alone (`target.prefer-dynamic-value no-dynamic-values`). So the text is given here, for every type that `is_enum` knows.
"""
import re

LOW = 0xFFFFFFFF
#: What may lie where the tag is, in the variant that has no number: a capacity, which is never above the largest `isize`;
#: a pointer that is never null; or anything else.
CAPACITY, POINTER, OTHER = "capacity", "pointer", "other"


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
        return "not known"
    variant, names = look(valobj)
    if variant is None:
        names = names[:8] + (["\u2026"] if len(names) > 8 else [])
        of = ", ".join(names[:-1]) + " or " + names[-1] if len(names) > 1 else "".join(names)
        return f"not known: {of}" if of else "not known"
    name = name_of(variant)
    try:
        # The variant's own value, so that it is the same whether LLDB gave `valobj` with a formatter's parts or raw.
        value = variant.GetChildMemberWithName("value").GetSyntheticValue()
        if value.GetNumChildren() == 0:
            return name
        parts = value.GetChildAtIndex(0).name in ("0", "__0")
        words = lldb_providers.TupleSummaryProvider if parts else lldb_providers.StructSummaryProvider
        return name + words(value, internal)
    except Exception:  # The variant is sure, and its parts cannot be told.
        return name


def give_text(debugger):
    """Has LLDB show `summary` for each type that `is_enum` knows; whether it can."""
    import lldb

    try:
        of = lldb.SBTypeNameSpecifier(f"{__name__}.is_enum", lldb.eFormatterMatchCallback)
        text = lldb.SBTypeSummary.CreateWithFunctionName(f"{__name__}.summary")
        return debugger.GetCategory("Rust").AddTypeSummary(of, text)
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
    if not give_text(debugger):
        print("oso: this LLDB shows Rust's enums as raw values")
