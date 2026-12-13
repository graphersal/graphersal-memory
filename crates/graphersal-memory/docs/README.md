# Copies for crates.io (temporary)

The images in `images/` are byte-for-byte copies of `/docs/images/`. They exist only because the
README of the PUBLISHED versions 0.4.0 and older uses relative image paths, which crates.io
resolves against `crates/graphersal-memory/`. Since the next release the README links are
absolute, and these copies and the `exclude` entry in `../Cargo.toml` can be deleted (this
directory is not packaged into the crate).
