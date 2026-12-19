# Homebrew formula for the CodeMySpec factory (macOS, Apple silicon): the Rust harness, its agents' runner and the
# line's steps, as the `workflow` command. `package/build` makes the tarball; __URL__ and __SHA256__ are filled
# in at a release. Homebrew reads the version from the url's v<version>.
class Codemyspec < Formula
  desc "CodeMySpec factory: builds your app on your machine with your own agents"
  homepage "https://codemyspec.com"
  url "__URL__"
  sha256 "__SHA256__"

  depends_on arch: :arm64
  depends_on "git"
  depends_on "just"
  depends_on "jq"

  def install
    libexec.install Dir["*"]
    # A wrapper, not a symlink, so the command resolves its root from libexec.
    (bin/"workflow").write <<~SH
      #!/bin/bash
      exec "#{libexec}/bin/workflow" "$@"
    SH
    chmod 0755, bin/"workflow"
  end

  service do
    run [opt_bin/"workflow", "start"]
    keep_alive true
    # launchd gives a bare PATH; the factory runs `claude`, `git` and `just`.
    environment_variables PATH: "#{HOMEBREW_PREFIX}/bin:#{Dir.home}/.local/bin:/usr/bin:/bin"
    log_path var/"log/codemyspec.log"
    error_log_path var/"log/codemyspec.log"
  end

  def caveats
    <<~EOS
      From your project's folder:
        workflow init --server https://codemyspec.com --project PROJECT-ID
        workflow sign-in
        brew services start codemyspec

      Install Claude Code (the `claude` command) yourself; brew does not provide it:
        curl -fsSL https://claude.ai/install.sh | bash
      then run `claude` once to sign in.

      Coming from 3.x: your projects in ~/.workflow are kept. Run `workflow sign-in`
      once more, then `brew services restart codemyspec`. A work 3.x had not finished
      is not carried over.
    EOS
  end

  test do
    assert_match "workflow", shell_output("#{bin}/workflow version")
  end
end
