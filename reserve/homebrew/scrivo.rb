# Template Homebrew formula for scrivo.
# Fill in `url` + `sha256` after your first tagged release, then distribute via a tap:
#   github.com/igarinpiano/homebrew-scrivo  ->  Formula/scrivo.rb
#   users then run:  brew install igarinpiano/scrivo/scrivo
class Scrivo < Formula
  desc "Terminal-native, VSCode-like IDE built on an embedded Neovim"
  homepage "https://github.com/igarinpiano/scrivo"
  version "0.0.1"
  license "Apache-2.0"

  # Create a release tarball for the tag, run `shasum -a 256` on it, and paste below:
  url "https://github.com/igarinpiano/scrivo/archive/refs/tags/v0.0.1.tar.gz"
  sha256 "FILL_ME_IN_AFTER_RELEASE"

  depends_on "rust" => :build
  depends_on "neovim"
  # Optional: scrivo shells out to `dirlens` (a separate CLI, not linked into scrivo's own
  # binary — see docs/DECISIONS.md 2026-07-20) for the Project Insights panel and as the
  # preferred Todo Tree backend (DESIGN.md §17.2, §17.4). If/when `dirlens` gets its own
  # Homebrew formula, declaring it here as `depends_on "dirlens"` would make `brew install
  # scrivo` pull it in automatically, giving users the "installed together" convenience
  # without any Cargo-level library coupling. Not added yet since a dirlens formula doesn't
  # exist yet at the time this template was written.

  def install
    system "cargo", "install", *std_cargo_args
  end

  test do
    assert_match "scrivo", shell_output("#{bin}/scrivo --version")
  end
end
