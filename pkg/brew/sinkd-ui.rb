# Homebrew formula (macOS). The window system is the system frameworks.
#
# homepage is https://sinkd.octoworks.dev
# head stays the git URL, because that is what brew clones.
#
#   brew install --head ./pkg/brew/sinkd-ui.rb

class SinkdUi < Formula
  desc "Desktop controller for the sinkd client"
  homepage "https://sinkd.octoworks.dev"
  head "https://github.com/krakjn/sinkd-ui.git", branch: "main"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args
  end

  test do
    assert_predicate bin / "sinkd-ui", :exist?
  end
end
