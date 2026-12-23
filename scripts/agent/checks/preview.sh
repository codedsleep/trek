# PDF preview, including page turns and returning to other previews. Run with:
#   scripts/agent-run.sh -- ~/.cache/trek-fixture/names < scripts/agent/checks/preview.sh
P=$(mktemp -d "$HOME/.cache/trek-agent/preview-XXXXXX")
magick -size 80x120 xc:steelblue xc:tan "$P/a book.PDF"
printf '%%PDF-broken\n' >"$P/broken.pdf"
cp "$HOME/.cache/trek-fixture/images/image-000.png" "$P/image.png"
cp "$P/a book.PDF" "$P/large.pdf"
truncate -s 65M "$P/large.pdf"
printf 'fn main() {}\n' >"$P/main.rs"
preview() { has "$(state)" " preview=$1 "; }

act go-to "'$P'"; settle 0.8
if command -v pdftoppm >/dev/null; then
    check "a PDF starts on its first page" preview 'pdf:a%20book.PDF page=1'
    vin type J; settle 0.5
    check "J turns one page" preview 'pdf:a%20book.PDF page=2'
    vin type J; settle 0.5
    check "J at the end leaves the last page visible" preview 'pdf:a%20book.PDF page=2'
    vin type K; settle 0.5
    check "K goes back one page" preview 'pdf:a%20book.PDF page=1'
    vin type J; settle 0.5
else
    check "a PDF gets a card without Poppler" preview 'info:a%20book.PDF'
fi
vin key j; settle 0.5
check "a broken PDF gets a card" preview 'info:broken.pdf'
vin key j; settle 0.5
check "an image still gets its own preview" preview 'image:image.png'
vin key j; settle 0.5
check "an oversized PDF gets a card" preview 'info:large.pdf'
vin key j; settle 0.5
check "code still gets a text preview" preview 'text:main.rs'
if command -v pdftoppm >/dev/null; then
    vin key Home; settle 0.5
    check "returning to a PDF starts at page one" preview 'pdf:a%20book.PDF page=1'
fi
rm -rf -- "$P"
