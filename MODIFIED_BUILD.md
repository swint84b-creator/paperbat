# Modified Paperbat build

Based on [Paperbat](https://github.com/TargetZero1/paperbat) 1.1.7 by TargetZero1 and
contributors, MIT licensed. Keep `LICENSE` when you share it.

## Added

| Feature | In the app | Command line |
|---|---|---|
| Smart compression, for any PDF | Compress > Smart | `paperbat compress in.pdf -o out.pdf --preset smart` |
| Smallest files | Compress > Smart, smallest | `--preset smart-small` |
| Translate or summarize with Claude | All tools > Translate or Summarize with Claude | |
| Office, web and e-book files to Markdown | All tools > Any Document to Markdown | `paperbat to-md report.docx -o report.md` |
| Markdown to PDF | All tools > Markdown to PDF | `paperbat from-md notes.md -o notes.pdf` |

## Build the Windows app without installing any tools

1. Fork this repository on GitHub.
2. Open **Actions**, choose **Build Windows app**, then **Run workflow**.
3. When it finishes, download **desktop-windows** under Artifacts.

Windows will warn about an unknown publisher, because the app isn't code-signed.

## Turn on MarkItDown

Install Python 3.10 or newer, then run:

    pip install "markitdown[docx,pptx,xlsx,xls,pdf,outlook]"

If the app can't find it, set the `PAPERBAT_MARKITDOWN` environment variable to the full path of
`markitdown.exe`.

## Limits

- Translate or Summarize with Claude needs a page made in Claude. Paperbat asks for its link once. It leaves
  one copy of the last PDF in the temporary files folder.
- The Smart presets discard detail in photos and paper. Keep the original of important scans.
- Markdown to PDF leaves pictures out, and code is not shown in a fixed-width font.
