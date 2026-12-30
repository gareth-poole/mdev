class Mdev < Formula
  desc "Run isolated Drupal development sites on Apple Silicon"
  homepage "https://github.com/gareth-poole/mdev"
  url "https://github.com/gareth-poole/mdev/releases/download/v0.3.1-alpha.5/mdev-0.3.1-alpha.5-arm64-macos.tar.gz"
  version "0.3.1-alpha.5"
  sha256 "5028c3c6a795f4cf424cffebc08aa68c9311a9594d1e90916c9efe8c696c5e2d"
  license "MIT"

  depends_on arch: :arm64
  depends_on macos: :tahoe

  def install
    bin.install "mdev"
  end

  def caveats
    <<~EOS
      Run mdev doctor to check Apple Container.
      If missing, install it with brew install container.
      Start the service with container system start.
      The first mdev start builds any missing image. HTTPS requires mkcert.
      From a Drupal project, run mdev init and mdev start.
    EOS
  end

  test do
    assert_equal "mdev #{version}", shell_output("#{bin}/mdev --version").strip
    system bin/"mdev", "init", "18080", "nginx", "--docroot", "public"
    assert_equal "port: 18080\nserver: nginx\ndocroot: public\n", (testpath/".mdev.yaml").read
  end
end
