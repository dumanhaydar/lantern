cask "lantern" do
  version "0.1.1"
  sha256 "6be572c06b6410f02546b0c6910ec40c13eb8920fdd2ecd0dccead3336ad2199"

  url "https://github.com/dumanhaydar/lantern/releases/download/v0.1.1/Lantern-#{version}.dmg"
  name "Lantern"
  desc "Player and ProRes exporter for MLV raw video (Magic Lantern, cinem)"
  homepage "https://github.com/dumanhaydar/lantern"

  conflicts_with formula: "lantern-cli"
  depends_on arch: :arm64
  depends_on macos: :monterey

  app "Lantern.app"
  binary "#{appdir}/Lantern.app/Contents/Helpers/lantern"
end
