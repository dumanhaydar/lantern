cask "lantern-cli" do
  version "0.1.2"
  sha256 "f4bac87abbf4ed97e9115fe2c73ae1b87e01643983e0f76fc8d23e1b3b451f10"

  url "https://github.com/dumanhaydar/lantern/releases/download/v0.1.2/lantern-cli-#{version}-macos-arm64.zip"
  name "lantern"
  desc "Export MLV raw video (Magic Lantern, cinem) to Apple ProRes 4444"
  homepage "https://github.com/dumanhaydar/lantern"

  conflicts_with cask: "lantern"
  depends_on arch: :arm64
  depends_on macos: :monterey

  binary "lantern-cli-#{version}/lantern"
end
