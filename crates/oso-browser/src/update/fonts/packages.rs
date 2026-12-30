//! The packages of the themes' fonts (ADR 0377, "What is compiled in"): one release asset of the
//! private repository for each family, with the size and SHA-256 of the archive and of each of
//! its four fonts. A changed font is a new release and a new line here, never a file replaced.
//!
//! Must not depend on: anything; it is data.

/// One font file of a package.
#[derive(Debug)]
pub(super) struct Font {
    /// Its file name, in the archive and in the person's fonts folder.
    pub(super) file: &'static str,
    pub(super) size: u64,
    /// In lowercase hex.
    pub(super) sha256: &'static str,
}

/// The archive of one family.
#[derive(Debug)]
pub struct Package {
    /// The family's name, as macOS and a theme's list have it.
    pub family: &'static str,
    /// The archive's one directory, which holds all of it.
    pub(super) folder: &'static str,
    /// The release asset's id.
    pub(super) asset: u64,
    /// The archive's size in bytes.
    pub size: u64,
    /// The archive's, in lowercase hex.
    pub(super) sha256: &'static str,
    pub(super) fonts: [Font; 4],
}

impl Package {
    /// How many bytes its four fonts take.
    #[must_use]
    pub fn installed_size(&self) -> u64 {
        self.fonts.iter().map(|font| font.size).sum()
    }
}

/// Every package, by family.
pub(super) const PACKAGES: &[Package] = &[
    Package {
        family: "Commit Mono Square",
        folder: "CommitMonoSquare",
        asset: 967_837_862,
        size: 21_190_792,
        sha256: "cb72cdf8d29cc38e3f8c39fcac950025762e3745efe66d90a207b71a3f20a5c2",
        fonts: [
            Font {
                file: "CommitMonoSquare-Regular.otf",
                size: 24_211_408,
                sha256: "2ddbbc79ce003b16d6237197fc68882cad33b1b341c5691ca853eddb80fcb283",
            },
            Font {
                file: "CommitMonoSquare-Bold.otf",
                size: 23_709_692,
                sha256: "ae07754334f2810be58fbbe72c47fbd01eb2e988d5a35b90295ff059175957ad",
            },
            Font {
                file: "CommitMonoSquare-Italic.otf",
                size: 24_614_956,
                sha256: "f9574422ffc25780dab05801967d427b838e622d92617dae1312151c0358b1ea",
            },
            Font {
                file: "CommitMonoSquare-BoldItalic.otf",
                size: 24_078_576,
                sha256: "17a2de387483f69203605c6cccc86e2d16c99e75970d7893e293352c103d9d06",
            },
        ],
    },
    Package {
        family: "Geist Mono Square",
        folder: "GeistMonoSquare",
        asset: 967_837_858,
        size: 16_032_248,
        sha256: "c450326018a754d192b6d3338d63d7957ee14771a23da67c23266cc89dbff06a",
        fonts: [
            Font {
                file: "GeistMonoSquare-Regular.otf",
                size: 17_172_072,
                sha256: "1b72b5f4586b8991765c3e7853531bf71ffd529b712e56f5783b3b30b835eb88",
            },
            Font {
                file: "GeistMonoSquare-Bold.otf",
                size: 17_762_768,
                sha256: "d020c4e95d1f01b16af800f42ac9312333b8ea6de03bdb81ec38b90025817c8d",
            },
            Font {
                file: "GeistMonoSquare-Italic.otf",
                size: 17_809_552,
                sha256: "2ae4d5fe8f736f7ea268897129f473822cc8e664cc8e47758a4d5d9ae0a79395",
            },
            Font {
                file: "GeistMonoSquare-BoldItalic.otf",
                size: 18_326_004,
                sha256: "c80bf3a1b4106c1ad92d6bd342a1d98f94b050f9714e4a25c50c91caa9735435",
            },
        ],
    },
    Package {
        family: "Go Mono Square UD",
        folder: "GoMonoSquareUD",
        asset: 967_837_854,
        size: 25_961_436,
        sha256: "262ab67997c15eb698dc35c17727ad8cf4520e3d46328f5bc2b3ca08282f8380",
        fonts: [
            Font {
                file: "GoMonoSquareUD-Mono.otf",
                size: 18_576_308,
                sha256: "3d5efd06e8c25e57d3a3e32e93cd6d4a92b8ca4792b23e7e5e6726391ddfa7be",
            },
            Font {
                file: "GoMonoSquareUD-Bold.otf",
                size: 29_923_336,
                sha256: "53c1ca8259c472c1b413913060ef0c75fe8768d8402bda920c08be277a54bded",
            },
            Font {
                file: "GoMonoSquareUD-Italic.otf",
                size: 19_071_868,
                sha256: "26737d1111d69a1696f8aeae3dffcedde3047e9254498a10d8140c347ad957a5",
            },
            Font {
                file: "GoMonoSquareUD-Bold-Italic.otf",
                size: 30_117_756,
                sha256: "45d82d058c49a41bf0db533bd51d46e53319152d5a67a17130abfe473b13b2ad",
            },
        ],
    },
    Package {
        family: "JB Mono Square",
        folder: "JBMonoSquare",
        asset: 967_837_860,
        size: 16_121_876,
        sha256: "550c482e9f3cb52ff61e5b296a91af844c8845a477eab91db297245a4ee2b20c",
        fonts: [
            Font {
                file: "JBMonoSquare-Regular.otf",
                size: 17_305_832,
                sha256: "bf1f1b810f3214305c83c45115e16626a1f36ba59fe3fa73dd66a70f7a9ce0c6",
            },
            Font {
                file: "JBMonoSquare-Bold.otf",
                size: 17_894_736,
                sha256: "f6497f7f5d64700b02d5a9a8b68f09367d619342e3daa4276bcd66b6e71dc1bf",
            },
            Font {
                file: "JBMonoSquare-Italic.otf",
                size: 17_945_796,
                sha256: "f4b6636a652f52c236d78f03f44290599cb03e4b9abbe0f99325633fe78d9ff3",
            },
            Font {
                file: "JBMonoSquare-BoldItalic.otf",
                size: 18_451_172,
                sha256: "f649ce76bb48dc80da9077969e6bd8971822400cfcf5ae0ad52ff61f73a97e50",
            },
        ],
    },
    Package {
        family: "OpenMono Square",
        folder: "OpenMonoSquare",
        asset: 967_837_856,
        size: 16_698_156,
        sha256: "2221355a8c76b1386a91b2d9199fb3d9d7db202ce1ff2f196acb9d21e4810263",
        fonts: [
            Font {
                file: "OpenMonoSquare-Mono.otf",
                size: 15_301_540,
                sha256: "4d7567a2064c337ceb887bc2e90055ca90c8cecbc0adab04d2ebdbcc0186ffe6",
            },
            Font {
                file: "OpenMonoSquare-Bold.otf",
                size: 15_346_892,
                sha256: "80be542fd7b51c86a356d7115cb3cf7ca11ee200d34c96388f4e4c6ee6aab22f",
            },
            Font {
                file: "OpenMonoSquare-Italic.otf",
                size: 15_507_184,
                sha256: "94c033f05a4ef3182dbe6af9de651a440b1c2c3b1b535bfc1c43e43cb9d33fe3",
            },
            Font {
                file: "OpenMonoSquare-Bold-Italic.otf",
                size: 15_522_260,
                sha256: "9112252c0da3cf328171e51a5474145930419e435d04cb67511c9c6172c6990b",
            },
        ],
    },
    Package {
        family: "Oxo Mono Square",
        folder: "OxoMonoSquare",
        asset: 967_838_393,
        size: 10_682_576,
        sha256: "114d41ee87b072b77104b5818db71df21a989086429540ee7c1861197e34e926",
        fonts: [
            Font {
                file: "OxoMonoSquare-Regular.otf",
                size: 10_956_016,
                sha256: "5d6479151d00eb7fcf024b01c884b74cfc4df1a2e056c12cb669a539e98b1e98",
            },
            Font {
                file: "OxoMonoSquare-Bold.otf",
                size: 11_041_136,
                sha256: "c41ef5d458afb414ad06a286f515d54cb475bbbc17cd503eb477cfde246af5b4",
            },
            Font {
                file: "OxoMonoSquare-Italic.otf",
                size: 11_135_676,
                sha256: "4194ead19a9215002cad87f2b42deec2d438d70de68d404f30cc4e216cf011be",
            },
            Font {
                file: "OxoMonoSquare-BoldItalic.otf",
                size: 11_186_004,
                sha256: "6d6f6a91e0452b0fcd024dbf3aceee536c8389519235bcd4de22a7a7cdbaa0ab",
            },
        ],
    },
    Package {
        family: "Pencil Mono Square",
        folder: "PencilMonoSquare",
        asset: 967_838_430,
        size: 27_932_056,
        sha256: "2298c3dce12577332fdead7ef5cdaf713f8e447b78f3118b53a354c30e61fd9d",
        fonts: [
            Font {
                file: "PencilMonoSquare-Regular.otf",
                size: 33_724_112,
                sha256: "0fb1a83d060065f1835c0f5f36aef4db676e61a4c20a862f58091ce76b1c500b",
            },
            Font {
                file: "PencilMonoSquare-Bold.otf",
                size: 35_293_612,
                sha256: "af05b475442169fbbe8d1e09b765b24d820c1548658f2317c64be0a24911929b",
            },
            Font {
                file: "PencilMonoSquare-Italic.otf",
                size: 34_513_984,
                sha256: "fa6836ef09c5672cea975878bea736ace301bf4af9632b70b79594244a954a72",
            },
            Font {
                file: "PencilMonoSquare-BoldItalic.otf",
                size: 36_143_372,
                sha256: "4b3a353f5712c9f7df24453e31793a8dcce8a1e6040b3a0f1a5dd56f56dd71bd",
            },
        ],
    },
];
