class Mdev < Formula
  desc "Run isolated Drupal development sites on Apple Silicon"
  homepage "https://github.com/gareth-poole/mdev"
  url "https://github.com/gareth-poole/mdev/archive/f3a8b377953d2e99368eafcd5197dad75543e0c4e2b86668e02a6ad56f0b1b86.tar.gz"
  version "0.3.1-alpha.1"
  sha256 "6e0b332e9a58d54597416a4bc14712624b7ad9099e2320ea85fb18eed22e1d9d"
  license "MIT"

  depends_on "rust" => :build
  depends_on arch: :arm64
  depends_on macos: :tahoe

  def install
    system "cargo", "install", *std_cargo_args, "--offline"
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
    system bin/"mdev", "init", "18080", "nginx"
    assert_equal "port: 18080\nserver: nginx\n", (testpath/".mdev.yaml").read
  end
end
