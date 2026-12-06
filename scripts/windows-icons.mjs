// Run only while compiling NSIS. Windows caches icons by path, including across upgrades.
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'

const [source, output] = process.argv.slice(2)
const ico = readFileSync(source)
const id = createHash('sha256').update(ico).digest('hex').slice(0, 12)
const entries = ico.readUInt16LE(4)
let png
for (let i = 0; i < entries; i++) {
  const entry = 6 + 16 * i
  if (ico[entry] !== 32 || ico[entry + 1] !== 32) continue
  const length = ico.readUInt32LE(entry + 8)
  const offset = ico.readUInt32LE(entry + 12)
  if (offset + length <= ico.length) png = ico.subarray(offset, offset + length)
  break
}
if (png?.subarray(0, 8).toString('hex') !== '89504e470d0a1a0a') {
  throw new Error('Windows tray icon requires a 32x32 PNG in the application ICO')
}
writeFileSync(output, [
  '!define SHELL_ICON "Simple-Harness-' + id + '.ico"',
  '!define TRAY_ICON_HEX ' + png.toString('hex'),
  '',
].join('\n'))
