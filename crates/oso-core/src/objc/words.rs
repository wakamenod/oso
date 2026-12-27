//! The words of C, C++ and Objective-C that the reader knows.
//!
//! Must not depend on: anything; these are lists.

pub(super) const KEYWORDS: &[&[u8]] = &[
    b"_Alignas",
    b"_Alignof",
    b"_Atomic",
    b"_Generic",
    b"_Nonnull",
    b"_Noreturn",
    b"_Null_unspecified",
    b"_Nullable",
    b"__asm__",
    b"__autoreleasing",
    b"__block",
    b"__bridge",
    b"__bridge_retained",
    b"__bridge_transfer",
    b"__extension__",
    b"__kindof",
    b"__nonnull",
    b"__nullable",
    b"__strong",
    b"__typeof",
    b"__typeof__",
    b"__unsafe_unretained",
    b"__unused",
    b"__weak",
    b"alignas",
    b"alignof",
    b"asm",
    b"break",
    b"case",
    b"catch",
    b"const",
    b"const_cast",
    b"constexpr",
    b"continue",
    b"decltype",
    b"default",
    b"do",
    b"dynamic_cast",
    b"else",
    b"enum",
    b"explicit",
    b"extern",
    b"for",
    b"goto",
    b"if",
    b"inline",
    b"mutable",
    b"noexcept",
    b"operator",
    b"register",
    b"reinterpret_cast",
    b"restrict",
    b"return",
    b"self",
    b"sizeof",
    b"static",
    b"static_cast",
    b"struct",
    b"super",
    b"switch",
    b"throw",
    b"try",
    b"typedef",
    b"typename",
    b"typeof",
    b"union",
    b"using",
    b"virtual",
    b"volatile",
    b"while",
];

/// C++'s keywords that are names in C: keywords only before a name, a `<` or a `:`.
pub(super) const KEYWORDS_BEFORE: &[&[u8]] = &[
    b"class",
    b"delete",
    b"friend",
    b"namespace",
    b"new",
    b"private",
    b"protected",
    b"public",
    b"template",
];

/// The keywords of a `@property (…)` and of a method's types.
pub(super) const ATTRIBUTES: &[&[u8]] = &[
    b"assign",
    b"atomic",
    b"bycopy",
    b"byref",
    b"class",
    b"copy",
    b"getter",
    b"in",
    b"inout",
    b"nonatomic",
    b"nonnull",
    b"null_resettable",
    b"null_unspecified",
    b"nullable",
    b"oneway",
    b"out",
    b"readonly",
    b"readwrite",
    b"retain",
    b"setter",
    b"strong",
    b"unsafe_unretained",
    b"weak",
];

/// The keywords after which no value has come yet, though they stand where one does.
pub(super) const VALUES: &[&[u8]] = &[b"self", b"super"];

pub(super) const CONSTANTS: &[&[u8]] = &[
    b"FALSE", b"NO", b"NULL", b"Nil", b"TRUE", b"YES", b"false", b"nil", b"nullptr", b"this",
    b"true",
];

pub(super) const TYPES: &[&[u8]] = &[
    b"BOOL",
    b"Class",
    b"FILE",
    b"IMP",
    b"SEL",
    b"_Bool",
    b"auto",
    b"bool",
    b"char",
    b"double",
    b"float",
    b"id",
    b"instancetype",
    b"int",
    b"long",
    b"short",
    b"signed",
    b"unichar",
    b"unsigned",
    b"void",
    b"wchar_t",
];

/// Whether `name` is a type's as C's library names them: `size_t`, `uint8_t`.
pub(super) fn is_type(name: &[u8]) -> bool {
    TYPES.contains(&name) || (name.len() > 2 && name.ends_with(b"_t"))
}

/// Whether `name` is written as a constant's: `MAX_SIZE`, but not `T`.
pub(super) fn is_all_capitals(name: &[u8]) -> bool {
    let name = &name[name.iter().take_while(|&&b| b == b'_').count()..];
    name.len() > 1
        && name[0].is_ascii_uppercase()
        && (name.iter()).all(|&b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}
