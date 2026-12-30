class Mdev < Formula
  desc "Run isolated Drupal development sites on Apple Silicon"
  homepage "https://github.com/gareth-poole/mdev"
  url "https://github.com/gareth-poole/mdev/releases/download/v0.3.1-alpha.3/mdev-0.3.1-alpha.3-arm64-macos.tar.gz"
  version "0.3.1-alpha.3"
  sha256 "c632e9787a7869c5ddda50d803cc07e7d6dd41bb854ed3e7ce7a9b04007a5a02"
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
