# Adds the man page and shell completions to dist's Homebrew formula, which
# installs only the binary (anything else in the archive ends up unused in
# share/subway-cli). The release workflow's publish job (publish.yml) runs it on
# the formula from the GitHub Release before pushing it to the tap.
#
#   ruby .github/patch-formula.rb path/to/subway-cli.rb
#
# The lines go into `def install`, right after `install_binary_aliases!`. That
# line comes from dist's formula template, so if a dist upgrade changes it, this
# fails rather than guessing.
#
# - The completions are generated at install time by running
#   `subway completions bash|zsh|fish`, Homebrew's usual way for tools that can
#   print their own (generate_completions_from_executable passes those three
#   shell names as they are, which `subway completions` accepts).
# - The man page is subway.1 at the root of every release archive, which is the
#   working directory of `def install`.

ANCHOR = /^    install_binary_aliases!\n/
ADDED = <<~RUBY.gsub(/^/, "    ")
  # Added by subway-cli's release workflow (.github/patch-formula.rb):
  generate_completions_from_executable(bin/"subway", "completions")
  man1.install "subway.1"
RUBY

path = ARGV.fetch(0) { abort "usage: ruby patch-formula.rb FORMULA" }
formula = File.read(path)
abort "#{path}: already has the man page and completions" if formula.include?("generate_completions_from_executable")

matches = formula.scan(ANCHOR).length
abort "#{path}: expected `install_binary_aliases!` once in def install, found it #{matches} times" if matches != 1
install = formula.index(/^  def install\n/)
abort "#{path}: found no `def install`" if install.nil?
abort "#{path}: `install_binary_aliases!` isn't inside def install" if formula.index(ANCHOR) < install

patched = formula.sub(ANCHOR) { |line| "#{line}\n#{ADDED}" }
[%(generate_completions_from_executable(bin/"subway", "completions")), %(man1.install "subway.1")].each do |line|
  abort "#{path}: the result lacks #{line}" unless patched.include?("    #{line}\n")
end

File.write(path, patched)
puts "Added the man page and completions to #{path}"
