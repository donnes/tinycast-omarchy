const assert = require("node:assert/strict")
const test = require("node:test")
const M = require("../Markdown.js")

const theme = { link: "#abc", codeBackground: "#222" }
const html = (md) => M.toHtml(md, theme)

test("markup in an answer is shown as text, never as HTML", () => {
  const out = html('Hi <img src="https://example.invalid/t.png"> and <script>x</script> ![pic](https://example.invalid/p.png)')
  assert.ok(!/<img|<script/i.test(out))
  assert.ok(out.includes("&lt;img src=&quot;https://example.invalid/t.png&quot;&gt;"))
})

test("only http links become links, and quotes cannot break out of the href", () => {
  assert.equal(html("[docs](https://example.com/a?b=1&c=2)"), '<p><a href="https://example.com/a?b=1&amp;c=2" style="color:#abc">docs</a></p>')
  assert.ok(!html("[x](javascript:alert(1))").includes("<a "))
  assert.ok(!html('[x](https://a.b/"onclick="y)').includes('"onclick'))
})

test("headings, emphasis, inline code and paragraphs", () => {
  assert.equal(html("# Title\n\nSome **bold**, *italic* and `a<b` text\nsecond line"),
    '<h3>Title</h3><p>Some <b>bold</b>, <i>italic</i> and <span style="background-color:#222">&nbsp;a&lt;b&nbsp;</span> text<br>second line</p>')
  assert.equal(html("2 * 3 * 4 and snake_case_name"), "<p>2 * 3 * 4 and snake_case_name</p>")
})

test("lists, numbered lists and quotes", () => {
  assert.equal(html("- one\n- two\n  more\n\n1. first\n2. second\n\n> quoted"),
    "<ul><li>one</li><li>two more</li></ul><ol><li>first</li><li>second</li></ol><blockquote>quoted</blockquote>")
})

test("code fences keep their text literally, even while still streaming", () => {
  assert.equal(html("```js\nconst a = `<b>` && **x**\n```\nafter"),
    '<table width="100%" cellpadding="8" bgcolor="#222"><tr><td><pre>const a = `&lt;b&gt;` &amp;&amp; **x**</pre></td></tr></table><p>after</p>')
  assert.ok(html("```\nunfinished **code").endsWith("<pre>unfinished **code</pre></td></tr></table>"))
})

test("tables render with a header row", () => {
  assert.equal(html("| A | B |\n|---|:-:|\n| 1 | **2** |"),
    '<table cellpadding="5"><tr><th align="left">A</th><th align="left">B</th></tr><tr><td align="left">1</td><td align="left"><b>2</b></td></tr></table>')
})
