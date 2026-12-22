# Hero GIF for the README. Reproduce with: cargo build --release && vhs docs/demo.tape
# At --speed 2.5 the replay reads: RETRYING ~5s, STUCK ~9s (panel.png), NEEDS YOU ~13s,
# ON TRACK ~17s, DONE ~24s. The demo slows down on its own while something is wrong.
# The demo opens in Constellation; `v` moves on to the full view. 100 columns or more give the
# two-column layout. The committed files show these steps, captured from tmux instead of vhs.
Output docs/demo.gif

Set Shell "bash"
Set FontSize 15
Set Width 964
Set Height 548
Set Padding 14
Set Theme "TokyoNight"
Set TypingSpeed 0

Hide
Type "export PATH=$PWD/target/release:$PATH HOME=$(mktemp -d) PS1='$ ' && clear"
Enter
Type "ari demo --speed 2.5"
Enter
Sleep 300ms
Type "v"
Sleep 300ms
Show

Sleep 11s
Screenshot docs/panel.png
Sleep 17s
