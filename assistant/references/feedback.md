# Bug reports and ideas

Deplex sends nothing by itself. You help the user write a good report, and it goes out **in the user's own name** after
**one clear yes** to the exact text.

**Security problems never go into a public issue.** Point to
`https://github.com/nrahkko/deplex/security/advisories/new`.

## Steps

1. **Is it really a bug?** Check `troubleshooting.md` and whether a newer version fixes it.
2. **Look for the same one:** `https://github.com/nrahkko/deplex/issues?q=` with a few keywords, or
   `gh issue list --repo nrahkko/deplex --state all --search "KEYWORDS"`. If it exists, offer to add a comment instead.
3. **Write it in English**, short and factual, one thing per issue:

   Bug: title `[Bug] …`
   ```
   ### What happened
   Steps, what you expected, what happened instead, how often.

   ### Technical details
   Deplex version, how it was installed, access level, browser or app, playback method and reasons, masked log lines.

   ### Deplex version
   X.Y.Z

   _Written with an AI assistant._
   ```
   Idea: title `[Idea] …`, headings `### The idea` (what and why), `### Area`, `### Deplex version`, and the same last line.

   Keep the last line: it tells the developers how the text was made.
4. **Remove anything private:** names, e-mail addresses, IP addresses, domains, titles watched, library and file names,
   keys, tokens. When in doubt, leave it out.
5. **Show the final title and text** and ask: "Send this publicly to Deplex's GitHub in your name?"
6. **Send:**
   - You have GitHub access of the user (a connector, or `gh auth status` works): create the issue in `nrahkko/deplex`, with
     `gh issue create --repo nrahkko/deplex --title "…" --body-file FILE`. Never ask for a GitHub password or token.
   - Otherwise give a link that opens a filled-in form; the user presses *Submit*. Connected: `draft_issue` makes it. By
     hand: `https://github.com/nrahkko/deplex/issues/new?template=bug.yml&title=…&what=…&details=…&version=…` or
     `template=idea.yml&title=…&idea=…&area=…&version=…`, every value URL-encoded, under 6000 characters in all.
7. Give the user the address of the issue. Send one report per yes; never send again or in a loop.
