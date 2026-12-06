cask "lantern" do
  version "0.1.2"
  sha256 "b49cbb86a4bd503ae3a2b8819b8b26ffaef4d41e365783e93d8429c60c7d7922"

  url "https://github.com/dumanhaydar/lantern/releases/download/v0.1.2/Lantern-#{version}.dmg"
  name "Lantern"
  desc "Player and ProRes exporter for MLV raw video (Magic Lantern, cinem)"
  homepage "https://github.com/dumanhaydar/lantern"

  conflicts_with cask: "lantern-cli"
  depends_on arch: :arm64
  depends_on macos: :monterey

  app "Lantern.app"
  binary "#{appdir}/Lantern.app/Contents/Helpers/lantern"
end
