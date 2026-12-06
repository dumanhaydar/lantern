cask "lantern-cli" do
  version "0.1.1"
  sha256 "e0866833dccf9357c8cd77a933f5efac6f7dc5ffdebc7ebddf078e09acdb428e"

  url "https://github.com/dumanhaydar/lantern/releases/download/v0.1.1/lantern-cli-#{version}-macos-arm64.zip"
  name "lantern"
  desc "Export MLV raw video (Magic Lantern, cinem) to Apple ProRes 4444"
  homepage "https://github.com/dumanhaydar/lantern"

  conflicts_with cask: "lantern"
  depends_on arch: :arm64
  depends_on macos: :monterey

  binary "lantern-cli-#{version}/lantern"
end
