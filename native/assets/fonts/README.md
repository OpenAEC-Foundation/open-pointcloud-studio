# Bundled native UI fonts

The native desktop loads Inter Regular, Medium and SemiBold for interface text
and Space Grotesk Medium for headings. The Rust UI crate embeds the static TTF
files from [its font assets](../../ui/assets/fonts). The repository’s
[Blueprint lockfile](../../../blueprint.lock) records their upstream revision
and Git object IDs. CI verifies the committed files against those pins.

The installers include the full SIL Open Font License texts from this directory
for [Inter](Inter-OFL.txt) and [Space Grotesk](SpaceGrotesk-OFL.txt).
