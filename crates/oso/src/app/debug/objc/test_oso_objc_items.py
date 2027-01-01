"""oso's formatter for Objective-C's `id` without LLDB: on values made here in the shapes that LLDB showed in the trials of ADR
0371. `python3 -I -B -m unittest discover -s` this directory runs them.

The stand-in looks for a value's text as LLDB does, and so can call the formatter from inside itself: in each category in turn, the
plain one first and Objective-C's last, by the name of the real class and then by that of the declared type."""
import contextlib
import io
import sys
import types
import unittest

import oso_objc_items as ours

POINTER, BUILT_IN, OTHER = "pointer to an object", "built in", "pointer"
NONE = types.SimpleNamespace(IsValid=lambda: False)


class Lldb:
    """What the formatter asks of LLDB, with the texts that LLDB has by itself for a class's name."""

    eTypeClassObjCObjectPointer, eBasicTypeObjCID, eDynamicDontRunTarget, eLanguageTypeObjC = POINTER, "id", "runs nothing", 16

    def __init__(self, takes=True):
        self.takes, self.plain, self.objc, self.calls = takes, {}, {}, 0
        self.SBTypeNameSpecifier = lambda name: name
        self.SBTypeSummary = types.SimpleNamespace(CreateWithFunctionName=lambda name: getattr(ours, name.split(".")[1]))

    def category(self, texts):
        return types.SimpleNamespace(IsValid=lambda: True, AddTypeSummary=lambda of, text: texts.setdefault(of, text) and self.takes)

    def GetDefaultCategory(self): return self.category(self.plain)
    def GetCategory(self, language): return self.category(self.objc) if language == 16 else NONE

    def text(self, value, names):
        for texts in (self.plain, self.objc):
            for name in names:
                if name in texts:
                    self.calls += 1
                    return texts[name](value, {})
        return None


class Value:
    """An object of the class `name`, declared as `id`. `known` is whether LLDB finds its class."""

    def __init__(self, name="Cart", at=0x1000, kind=POINTER, known=True, declared="id", parts=None, lldb=None):
        self.name, self.at, self.kind, self.known, self.declared = name, at, kind, known, declared
        self.parts, self.asked, self.lldb = parts or {}, [], lldb

    def IsValid(self): return True
    def GetNonSyntheticValue(self): return self
    def GetValueAsUnsigned(self, _fail): return self.at
    def GetChildMemberWithName(self, name): return self.parts.get(name, NONE)
    def GetType(self):
        kind = types.SimpleNamespace(GetTypeClass=lambda: self.kind, GetBasicType=lambda: "id" if self.kind == BUILT_IN else "none")
        return types.SimpleNamespace(GetCanonicalType=lambda: kind)
    def GetDynamicValue(self, how):
        self.asked.append(how)
        return types.SimpleNamespace(
            IsValid=lambda: True, IsDynamic=lambda: self.known, GetTypeName=lambda: self.name,
            GetSummary=lambda: self.lldb.text(self, [self.name.rstrip(" *"), self.declared]))
    def shown(self):
        """What the row shows: the text by the declared type alone, as oso has LLDB leave real types alone."""
        return self.lldb.text(self, [self.declared])


class WithLldb(unittest.TestCase):
    def setUp(self):
        self.use(Lldb())

    def use(self, lldb):
        self.lldb = lldb
        sys.modules["lldb"] = lldb
        self.addCleanup(sys.modules.pop, "lldb", None)
        lldb.objc.update({"__NSCFConstantString": lambda value, _: '@"two"', "__NSCFNumber": lambda value, _: "(int)1"})
        said = io.StringIO()
        with contextlib.redirect_stdout(said):
            getattr(ours, "__lldb_init_module")(lldb, {})
        return said.getvalue()

    def value(self, *given, **named):
        return Value(*given, **named, lldb=self.lldb)


class Objects(WithLldb):
    def test_an_item_has_the_text_of_its_real_class(self):
        for kind in (POINTER, BUILT_IN):  # A set's item, and an array's.
            item = self.value("__NSCFConstantString", kind=kind)
            self.assertEqual(item.shown(), '@"two"')
            self.assertEqual(item.asked, ["runs nothing"])
        self.assertEqual(self.value("__NSCFNumber *").shown(), "(int)1")
        self.assertEqual(self.value(at=0).shown(), "nil")

    def test_a_class_without_a_text_shows_its_name_and_asks_once_more_at_most(self):
        item = self.value("Cart *")
        self.assertEqual(item.shown(), "Cart")
        self.assertEqual((len(item.asked), self.lldb.calls), (1, 2))
        self.assertFalse(ours.now.inside)

    def test_what_has_no_class_to_be_found_keeps_its_address_alone(self):
        for value in (self.value(known=False), self.value("id"), self.value("")):
            self.assertEqual(value.shown(), "")
        # A way that this LLDB does not have; and the next one is asked as ever.
        value = self.value()
        value.GetDynamicValue = None
        self.assertEqual(value.shown(), "")
        self.assertEqual(self.value("__NSCFNumber").shown(), "(int)1")

    def test_another_language_s_type_of_that_name_is_never_asked_for_its_real_one(self):
        value = self.value("Base *", kind=OTHER)
        self.assertEqual((value.shown(), value.asked), ("", []))

    def test_a_dictionary_s_item_has_its_key_and_its_value(self):
        pair = lambda **parts: self.value(declared=ours.PAIR, kind=OTHER, parts=parts).shown()
        key, held = self.value("__NSCFConstantString"), self.value("__NSCFNumber")
        self.assertEqual(pair(key=key, value=held), '@"two": (int)1')
        self.assertEqual(pair(key=self.value("x" * 200), value=held), "x" * 59 + "\u2026: (int)1")
        for parts in ({}, dict(key=key), dict(key=key, value=self.value(known=False))):
            self.assertEqual(pair(**parts), "")


class Place(WithLldb):
    """What the script does as LLDB loads it."""

    def test_the_text_of_an_object_stands_among_objective_c_s(self):
        self.assertEqual((list(self.lldb.plain), self.lldb.plain[ours.PAIR]), ([ours.PAIR], ours.pair_summary))
        self.assertIs(self.lldb.objc["id"], ours.summary)

    def test_in_an_earlier_place_it_would_hide_lldb_s_own(self):
        """What the trial of 2027-01-01 showed: a class's name in place of its text."""
        self.lldb.plain["id"] = self.lldb.objc.pop("id")
        self.assertEqual(self.value("__NSCFConstantString").shown(), "__NSCFConstantString")

    def test_an_lldb_that_takes_no_such_text_is_told_of(self):
        self.assertEqual(self.use(Lldb()), "")
        self.assertIn("as addresses", self.use(Lldb(takes=False)))
        without = Lldb()
        without.GetCategory = lambda language: NONE
        self.assertIn("as addresses", self.use(without))
        without = Lldb()
        del without.SBTypeSummary
        self.assertIn("as addresses", self.use(without))


if __name__ == "__main__":
    unittest.main()
