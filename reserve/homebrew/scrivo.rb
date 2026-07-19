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

  def install
    system "cargo", "install", *std_cargo_args
  end

  test do
    assert_match "scrivo", shell_output("#{bin}/scrivo --version")
  end
end
