"""oso's own formatter for Objective-C's `id` in LLDB (ADR 0371): "some object", which is what a list's items are.

LLDB gives an object its text by its real class, and oso has it leave real types alone (`target.prefer-dynamic-value
no-dynamic-values`), as that search left a program hanging once. So an item showed as an address. This asks for the real class of
the one value that is shown, by the way that LLDB takes itself for the text of a list, and only of what is an object of
Objective-C: a type of another language that is called `id` too is left alone.

The text is LLDB's own for that class, else the class's name. Where neither is to be had the address stands alone, as before.

LLDB looks for a value's text by its real class and then by its declared type, in one category after another, and its own texts for
Objective-C stand in the last. So this one stands there too: in an earlier one LLDB would take it for the real class as well, and call
it from inside itself.
"""
import threading

#: What LLDB calls a dictionary's item: a made-up type with a key and a value, each an `id`.
PAIR = "__lldb_autogen_nspair"
#: The most characters of a key and of a value in the row of their pair.
PART = 60


class Now(threading.local):
    """Whether a text is being made: LLDB can ask for one of the same object while it looks for its class's."""

    inside = False


now = Now()


def is_object(value):
    """Whether the value is an object of Objective-C by its declared type. What an array holds has the built-in `id` itself, and
    any other the pointer that `id` stands for."""
    import lldb

    kind = value.GetType().GetCanonicalType()
    return kind.GetTypeClass() == lldb.eTypeClassObjCObjectPointer or kind.GetBasicType() == lldb.eBasicTypeObjCID


def text_of(value):
    """The text of an object, or an empty one."""
    import lldb

    value = value.GetNonSyntheticValue()
    if not value.IsValid() or not is_object(value):
        return ""
    if value.GetValueAsUnsigned(0) == 0:
        return "nil"
    real = value.GetDynamicValue(lldb.eDynamicDontRunTarget)
    if not real.IsValid() or not real.IsDynamic():
        return ""
    name = (real.GetTypeName() or "").rstrip(" *")
    if name in ("", "id"):  # Its class is not known.
        return ""
    return real.GetSummary() or name


def summary(value, _dict):
    """What stands behind an object's address."""
    if now.inside:  # LLDB has no text for the class, and came to its declared type.
        return ""
    now.inside = True
    try:
        return text_of(value)
    except Exception:  # An LLDB that has no such way, or memory that cannot be read.
        return ""
    finally:
        now.inside = False


def part(pair, name):
    """The key or the value of a pair, or None."""
    value = pair.GetChildMemberWithName(name)
    text = summary(value, None) if value.IsValid() else ""
    return text if len(text) <= PART else text[:PART - 1] + "\u2026"


def pair_summary(value, _dict):
    """`key: value` for a dictionary's item, if both have a text."""
    try:
        pair = value.GetNonSyntheticValue()
        key, held = part(pair, "key"), part(pair, "value")
        return f"{key}: {held}" if key and held else ""
    except Exception:
        return ""


def __lldb_init_module(debugger, _dict):
    import lldb

    try:
        given = []
        # A pair is a plain structure to LLDB, which it does not look for among Objective-C's texts.
        for category, name, tells in ((debugger.GetCategory(lldb.eLanguageTypeObjC), "id", summary),
                                      (debugger.GetDefaultCategory(), PAIR, pair_summary)):
            text = lldb.SBTypeSummary.CreateWithFunctionName(f"{__name__}.{tells.__name__}")
            given.append(category.IsValid() and category.AddTypeSummary(lldb.SBTypeNameSpecifier(name), text))
        if all(given):
            return
    except Exception:
        pass
    print("oso: this LLDB shows the items of Objective-C's lists as addresses")
