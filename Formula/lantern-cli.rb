class LanternCli < Formula
  desc "Export MLV raw video (Magic Lantern, cinem) to Apple ProRes 4444"
  homepage "https://github.com/dumanhaydar/lantern"
  url "https://github.com/dumanhaydar/lantern/releases/download/v0.1.1/lantern-cli-0.1.1-macos-arm64.zip"
  version "0.1.1"
  sha256 "e0866833dccf9357c8cd77a933f5efac6f7dc5ffdebc7ebddf078e09acdb428e"
  license "GPL-2.0-or-later"

  depends_on arch: :arm64
  depends_on :macos

  def install
    bin.install "lantern"
  end

  test do
    assert_match "ProRes", shell_output("#{bin}/lantern --help")
  end
end
