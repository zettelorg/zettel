const link =
  '<svg class="octicon octicon-link" viewBox="0 0 16 16" version="1.1" width="16" height="16" aria-hidden="true"><title>Link</title><path d="m7.775 3.275 1.25-1.25a3.5 3.5 0 1 1 4.95 4.95l-2.5 2.5"></path></svg>';
const box = (checked: boolean) =>
  `<input type="checkbox" id="" disabled="" class="task-list-item-checkbox"${checked ? ' checked=""' : ""}>`;

/**
 * A made-up README as it is copied from a page of GitHub: headings with a link to themselves, task
 * lists with real checkboxes, code in spans of colours under a wrapper that names the language, and
 * a note as GitHub draws its alerts.
 */
export const github = `<meta charset='utf-8'><div class="markdown-heading" dir="auto"><h2 tabindex="-1" class="heading-element" dir="auto">Release checklist</h2><a id="user-content-release-checklist" class="anchor" aria-label="Permalink: Release checklist" href="#release-checklist">${link}</a></div>
<p dir="auto">Run <code>mise run ci</code> before you <strong>tag</strong>, <em>always</em>. Not <del>sometimes</del>. See <a href="https://github.com/example/zettel/releases" rel="nofollow">the releases</a> <g-emoji class="g-emoji" alias="rocket">🚀</g-emoji></p>
<ul class="contains-task-list">
<li class="task-list-item">${box(true)} Changelog written</li>
<li class="task-list-item">${box(false)} Image pushed
<ul class="contains-task-list">
<li class="task-list-item">${box(true)} amd64</li>
</ul>
</li>
</ul>
<ol dir="auto">
<li>Tag</li>
<li>Push
<ul dir="auto">
<li>to the mirror too</li>
</ul>
</li>
</ol>
<div class="highlight highlight-source-rust notranslate position-relative overflow-auto" dir="auto"><pre><span class="pl-k">fn</span> <span class="pl-en">main</span>() {
    <span class="pl-en">println!</span>(<span class="pl-s"><span class="pl-pds">"</span>hi<span class="pl-pds">"</span></span>);
}</pre><div class="zeroclipboard-container"><clipboard-copy aria-label="Copy" class="ClipboardButton btn btn-invisible js-clipboard-copy m-2 p-0 d-flex flex-justify-center flex-items-center" data-copy-feedback="Copied!" value="fn main() {}" tabindex="0" role="button"><svg aria-hidden="true" viewBox="0 0 16 16" class="octicon octicon-copy"><title>Copy</title><path d="M0 6.75C0 5.784.784 5 1.75 5h1.5"></path></svg></clipboard-copy></div></div>
<markdown-accessiblity-table><table role="table">
<thead>
<tr>
<th>Platform</th>
<th>Status</th>
</tr>
</thead>
<tbody>
<tr>
<td>linux/amd64</td>
<td>ok</td>
</tr>
</tbody>
</table></markdown-accessiblity-table>
<blockquote>
<p dir="auto">Ship it.</p>
</blockquote>
<div class="markdown-alert markdown-alert-warning" dir="auto"><p class="markdown-alert-title" dir="auto"><svg class="octicon octicon-alert mr-2" viewBox="0 0 16 16" version="1.1" width="16" height="16" aria-hidden="true"><path d="M6.457 1.047c.659-1.234 2.427-1.234 3.086 0l6.082 11.378"></path></svg>Warning</p><p dir="auto">Do not tag on a Friday.</p><p dir="auto">Really.</p></div>
<p dir="auto"><a target="_blank" rel="noopener noreferrer" href="https://github.com/example/zettel/blob/main/docs/shot.png"><img src="https://github.com/example/zettel/raw/main/docs/shot.png" alt="The editor" style="max-width: 100%;"></a></p>
<hr>
<p dir="auto">Done.</p>`;
