function escapeHtml(text) {
  return String(text).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;")
}

function inline(text, theme) {
  return String(text).split(/(`[^`\n]+`)/).map(function(part) {
    if (part.length > 2 && part.charAt(0) === "`" && part.charAt(part.length - 1) === "`") {
      return '<span style="background-color:' + theme.codeBackground + '">&nbsp;' + escapeHtml(part.slice(1, -1)) + "&nbsp;</span>"
    }
    return escapeHtml(part)
      .replace(/\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)/g, '<a href="$2" style="color:' + theme.link + '">$1</a>')
      .replace(/\*\*([^*\n]+)\*\*/g, "<b>$1</b>")
      .replace(/(^|[^*\w])\*([^*\s][^*\n]*)\*(?!\w)/g, "$1<i>$2</i>")
      .replace(/(^|[^\w])_([^_\s][^_\n]*)_(?!\w)/g, "$1<i>$2</i>")
      .replace(/~~([^~\n]+)~~/g, "<s>$1</s>")
  }).join("")
}

function tableCells(line) {
  return line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map(function(cell) { return cell.trim() })
}

function toHtml(markdown, theme) {
  var lines = String(markdown || "").replace(/\r\n?/g, "\n").split("\n")
  var out = []
  var paragraph = []
  var list = ""

  function flushParagraph() {
    if (paragraph.length > 0) out.push("<p>" + paragraph.join("<br>") + "</p>")
    paragraph = []
  }
  function closeList() {
    if (list) out.push("</" + list + ">")
    list = ""
  }
  function flush() {
    flushParagraph()
    closeList()
  }

  for (var i = 0; i < lines.length; i++) {
    var line = lines[i]
    var fence = /^\s*(```|~~~)/.exec(line)
    if (fence) {
      flush()
      var code = []
      for (i++; i < lines.length && lines[i].trim().indexOf(fence[1]) !== 0; i++) code.push(lines[i])
      out.push('<table width="100%" cellpadding="8" bgcolor="' + theme.codeBackground + '"><tr><td><pre>' + escapeHtml(code.join("\n")) + "</pre></td></tr></table>")
      continue
    }
    if (!line.trim()) {
      flush()
      continue
    }
    var heading = /^(#{1,6})\s+(.*)$/.exec(line)
    if (heading) {
      flush()
      var level = heading[1].length <= 2 ? "h3" : "h4"
      out.push("<" + level + ">" + inline(heading[2], theme) + "</" + level + ">")
      continue
    }
    if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      flush()
      out.push("<hr>")
      continue
    }
    if (/^\s*\|.*\|\s*$/.test(line)) {
      flush()
      var rows = []
      for (; i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i]); i++) rows.push(tableCells(lines[i]))
      i--
      var hasHeader = rows.length > 1 && rows[1].every(function(cell) { return /^:?-+:?$/.test(cell) })
      var html = '<table cellpadding="5">'
      rows.forEach(function(cells, index) {
        if (hasHeader && index === 1) return
        var tag = hasHeader && index === 0 ? "th" : "td"
        html += "<tr>" + cells.map(function(cell) { return "<" + tag + ' align="left">' + inline(cell, theme) + "</" + tag + ">" }).join("") + "</tr>"
      })
      out.push(html + "</table>")
      continue
    }
    var item = /^\s*([-*+]|\d+[.)])\s+(.*)$/.exec(line)
    if (item) {
      flushParagraph()
      var kind = /\d/.test(item[1]) ? "ol" : "ul"
      if (list !== kind) {
        closeList()
        out.push("<" + kind + ">")
        list = kind
      }
      out.push("<li>" + inline(item[2], theme) + "</li>")
      continue
    }
    var quote = /^\s*>\s?(.*)$/.exec(line)
    if (quote) {
      flush()
      out.push("<blockquote>" + inline(quote[1], theme) + "</blockquote>")
      continue
    }
    if (list && /^\s+\S/.test(line)) {
      out.push(out.pop().replace(/<\/li>$/, " " + inline(line.trim(), theme) + "</li>"))
      continue
    }
    closeList()
    paragraph.push(inline(line, theme))
  }
  flush()
  return out.join("")
}

if (typeof module !== "undefined") {
  module.exports = { toHtml: toHtml, escapeHtml: escapeHtml }
}
