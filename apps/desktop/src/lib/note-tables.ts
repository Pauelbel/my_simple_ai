import { DOMParser, DOMSerializer, Fragment, Slice, type Node, type Schema } from '@milkdown/kit/prose/model'
import { closeHistory } from '@milkdown/kit/prose/history'
import { Selection, type Transaction } from '@milkdown/kit/prose/state'
import { addColumn, CellSelection, deleteColumn, handlePaste, isInTable, selectedRect, TableMap } from '@milkdown/kit/prose/tables'
import type { EditorView } from '@milkdown/kit/prose/view'

export type TableSelection = { from: number; to: number; width: number }
type ClipboardTable = { html: string; text: string }
type ImportedTable = { node: Node; rowCount: number }
type ReadMarkdown = (text: string) => Node
type ClipboardCell = { content: Node; alignment?: string }

export function tableSelection(view: EditorView): TableSelection | undefined {
  if (!isInTable(view.state)) return
  const { left, right, map } = selectedRect(view.state)
  return { from: left, to: right - 1, width: map.width }
}

function columns(tr: Transaction, start: number, table: Node, anchor: number, head: number) {
  const { map, width } = TableMap.get(table)
  const position = (index: number) => tr.doc.resolve(start + map[Math.min(index, width - 1)])
  return CellSelection.colSelection(position(anchor), position(head))
}

export function selectTableColumn(view: EditorView, index: number, extend: boolean) {
  if (!isInTable(view.state)) return
  const { table, tableStart, map, left } = selectedRect(view.state)
  const { selection } = view.state
  const anchor = selection instanceof CellSelection ? map.colCount(selection.$anchorCell.pos - tableStart) : left
  const tr = view.state.tr
  view.dispatch(tr.setSelection(columns(tr, tableStart, table, extend ? anchor : index, index)))
}

export function insertTableColumns(view: EditorView, side: 'left' | 'right', count: number) {
  if (!isInTable(view.state) || !Number.isInteger(count) || count < 1 || count > 100) return
  const rect = selectedRect(view.state)
  const at = rect[side]
  const tr = closeHistory(view.state.tr)
  for (let index = 0; index < count; index++) addColumn(tr, rect, at)
  const table = tr.doc.nodeAt(rect.tableStart - 1)
  if (table) {
    view.dispatch(tr.setSelection(columns(tr, rect.tableStart, table, at, at + count - 1)))
    view.focus()
  }
}

export function removeTableColumns(view: EditorView) {
  if (!isInTable(view.state)) return
  const { left, tableStart } = selectedRect(view.state)
  deleteColumn(view.state, (tr) => {
    const table = tr.doc.nodeAt(tableStart - 1)
    if (table) {
      view.dispatch(closeHistory(tr).setSelection(columns(tr, tableStart, table, left, left)))
      view.focus()
    }
  })
}

export function copyableTable(view: EditorView, selected: boolean): Node | undefined {
  if (!isInTable(view.state)) return
  const { table, tableStart, left, right, map } = selectedRect(view.state)
  if (!selected || (left === 0 && right === map.width)) return table
  const slice = columns(view.state.tr, tableStart, table, left, right - 1).content()
  return table.copy(slice.content)
}

export function tableClipboardHtml(table: Node) {
  const fragment = document.createElement('div')
  fragment.append(DOMSerializer.fromSchema(table.type.schema).serializeNode(table))
  return fragment.innerHTML
}

export async function writeTableClipboard(table: Node, markdown: string) {
  const html = tableClipboardHtml(table)
  if (typeof ClipboardItem === 'function' && navigator.clipboard.write) {
    try {
      await navigator.clipboard.write([new ClipboardItem({
        'text/html': new Blob([html], { type: 'text/html' }),
        'text/plain': new Blob([markdown], { type: 'text/plain' }),
      })])
      return
    } catch { /* Fall back to the text clipboard on WebViews without rich clipboard access. */ }
  }
  await navigator.clipboard.writeText(markdown)
}

export async function readTableClipboard(): Promise<ClipboardTable> {
  if (navigator.clipboard.read) {
    try {
      for (const item of await navigator.clipboard.read()) {
        const get = async (type: string) => item.types.includes(type) ? (await item.getType(type)).text() : ''
        const [html, text] = await Promise.all([get('text/html'), get('text/plain')])
        if (html || text) return { html, text }
      }
    } catch { /* Some engines expose only readText from application windows. */ }
  }
  return { html: '', text: await navigator.clipboard.readText() }
}

function fromRows(schema: Schema, rows: (ClipboardCell | undefined)[][]) {
  const width = rows.reduce((max, row) => Math.max(max, row.length), 0)
  if (!width) return
  const rowCount = rows.length
  if (rowCount === 1) rows.push([])
  const { table, table_header_row, table_row, table_header, table_cell, paragraph } = schema.nodes
  const node = table.createChecked(null, rows.map((row, index) => {
    const rowType = index ? table_row : table_header_row
    const cellType = index ? table_cell : table_header
    return rowType.createChecked(null, Array.from({ length: width }, (_, index) => {
      const cell = row[index]
      return cellType.createChecked(cell?.alignment ? { alignment: cell.alignment } : null,
        cell?.content ?? paragraph.create())
    }))
  }))
  return { node, rowCount }
}

function fromHtml(schema: Schema, source: string, onlyTable: boolean): ImportedTable | undefined {
  const template = document.createElement('template')
  template.innerHTML = source
  const table = template.content.querySelector('table')
  if (!table) return
  if (onlyTable) {
    table.remove()
    template.content.querySelectorAll('style, script, title').forEach(element => element.remove())
    if (template.content.textContent?.trim() || template.content.querySelector('img, hr, table')) return
  }
  const parser = DOMParser.fromSchema(schema)
  const paragraph = schema.nodes.paragraph
  const rows = Array.from(table.rows, () => [] as (ClipboardCell | undefined)[])
  Array.from(table.rows).forEach((row, y) => {
    let x = 0
    for (const cell of Array.from(row.cells)) {
      while (x in rows[y]) x++
      const parsed = parser.parse(cell)
      const text = parsed.textBetween(0, parsed.content.size, ' ')
      const content = parsed.childCount === 1 && parsed.firstChild?.type === paragraph
        ? parsed.firstChild : paragraph.create(null, text ? schema.text(text) : null)
      const alignment = cell.style.textAlign || cell.getAttribute('align')
      rows[y][x] = { content, alignment: alignment === 'right' || alignment === 'center' ? alignment : undefined }
      for (let dy = 0; dy < Math.min(cell.rowSpan || 1, rows.length - y); dy++) {
        for (let dx = 0; dx < cell.colSpan; dx++) {
          if (dx || dy) rows[y + dy][x + dx] ??= { content: paragraph.create() }
        }
      }
      x += cell.colSpan
    }
  })
  return fromRows(schema, rows)
}

function fromTsv(schema: Schema, source: string): ImportedTable | undefined {
  if (!source.includes('\t')) return
  const rows = [[]] as ClipboardCell[][]
  const paragraph = schema.nodes.paragraph
  const field = /(?:"((?:[^"]|"")*)"|([^\t\r\n]*))([\t\r\n]|$)/gy
  const text = source.replace(/\r\n?/gu, '\n')
  while (field.lastIndex < text.length) {
    const match = field.exec(text)
    if (!match) return
    const value = (match[1]?.replaceAll('""', '"') ?? match[2]).replaceAll('\n', ' ')
    rows.at(-1)!.push({ content: paragraph.create(null, value ? schema.text(value) : null) })
    if (match[3] === '\n' && field.lastIndex < text.length) rows.push([])
    if (match[3] === '\t' && field.lastIndex === text.length) rows.at(-1)!.push({ content: paragraph.create() })
  }
  return fromRows(schema, rows)
}

export function parseTableClipboard(schema: Schema, { html, text }: ClipboardTable, markdown: ReadMarkdown,
  explicit = false): ImportedTable | undefined {
  if (/<table[\s>]/iu.test(html)) return fromHtml(schema, html, !explicit)
  if (/^\s*\|?.*---+.*\|.*$/mu.test(text)) {
    const parsed = markdown(text)
    if (parsed.childCount === 1 && parsed.firstChild?.type === schema.nodes.table) {
      return { node: parsed.firstChild, rowCount: parsed.firstChild.childCount }
    }
  }
  // Indentation alone can be ordinary text or code rather than spreadsheet data.
  if (explicit || /^\S[^\r\n]*\t/mu.test(text)) return fromTsv(schema, text)
}

export function pasteTable(view: EditorView, event: ClipboardEvent, table: ImportedTable) {
  if (isInTable(view.state)) {
    const { top, bottom } = selectedRect(view.state)
    const height = view.state.selection instanceof CellSelection ? bottom - top : table.rowCount
    const { table_header_row, table_row, table_header, table_cell } = view.state.schema.nodes
    const rows = Array.from({ length: height }, (_, index) => {
      const source = table.node.child(index % table.rowCount)
      const isHeader = top + index === 0
      const cellType = isHeader ? table_header : table_cell
      const cells: Node[] = []
      source.forEach(cell => cells.push(cellType.createChecked(cell.attrs, cell.content)))
      return (isHeader ? table_header_row : table_row).createChecked(null, cells)
    })
    return handlePaste(view, event, new Slice(Fragment.from(rows), 0, 0))
  }
  const { empty, $from } = view.state.selection
  const tr = closeHistory(view.state.tr)
  if (empty && $from.depth && $from.parent.isTextblock && $from.parent.content.size) {
    const at = $from.after()
    const $at = view.state.doc.resolve(at)
    if ($at.parent.canReplaceWith($at.index(), $at.index(), table.node.type)) {
      tr.insert(at, table.node)
      tr.setSelection(Selection.near(tr.doc.resolve(at + 1)))
    }
  }
  if (!tr.docChanged) tr.replaceSelectionWith(table.node, false)
  if (!tr.docChanged) return false
  view.dispatch(tr.scrollIntoView())
  return true
}

export function pasteTableBelow(view: EditorView, pos: number, original: Node, table: Node) {
  if (view.isDestroyed || view.state.doc.nodeAt(pos) !== original) return false
  const at = pos + original.nodeSize
  const $at = view.state.doc.resolve(at)
  if (!$at.parent.canReplaceWith($at.index(), $at.index(), table.type)) return false
  const tr = closeHistory(view.state.tr).insert(at, table)
  view.dispatch(tr.setSelection(Selection.near(tr.doc.resolve(at + 1))).scrollIntoView())
  view.focus()
  return true
}
