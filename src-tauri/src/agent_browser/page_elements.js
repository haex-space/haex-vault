// What the page script (page_script.js) works with: its limits, and how it finds the operable
// elements of a document, names them and reads their facts (spec 065, research R4, R7, R20).
// Rust puts this file in front of page_script.js inside one function (read.rs), so the names
// below are that script's own, made anew for every call, and the page sees none of them.
/* eslint-disable no-unused-vars */

const MAX_TEXT = 100000
const MAX_ELEMENTS = 2000
const MAX_NAME = 100
// What the walk over the page looks at (research R20): the nodes it visits, the widgets it lists
// and the nodes whose name it works out to decide that, so a page where everything has a pointer
// cursor does not drown the real elements or take long.
const MAX_SCAN = 20000
const MAX_WIDGETS = 100
const MAX_CANDIDATES = 1000
const MAX_WIDGET_NAME = 80
const MEDIA = ['video', 'audio', 'embed', 'object']
const OPERABLE = [
  'a[href]',
  'button',
  'input:not([type="hidden"])',
  'select',
  'textarea',
  'summary',
  '[contenteditable="true"]',
  '[role="button"]',
  '[role="link"]',
  '[role="checkbox"]',
  '[role="radio"]',
  '[role="tab"]',
  '[role="menuitem"]',
  '[role="switch"]',
  '[role="combobox"]',
].join(',')

const clean = (text) => (text || '').replace(/\s+/g, ' ').trim()
const cut = (text, max) =>
  text.length > max ? text.slice(0, max - 1) + '…' : text

const rendered = (el) => {
  if (!el.getClientRects().length) return false
  const style = getComputedStyle(el)
  return style.visibility !== 'hidden' && style.display !== 'none'
}

const inView = (el) => {
  const r = el.getBoundingClientRect()
  return (
    r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth
  )
}

// The elements the walk found by looks (a pointer cursor, a tabindex, an onclick) and not by
// being a control; this call's own, since the page's world and its marks differ per call.
const widgets = new WeakSet()

const kindOf = (el) => {
  const tag = el.tagName.toLowerCase()
  if (tag === 'canvas') return 'canvas'
  if (MEDIA.includes(tag)) return 'media'
  if (widgets.has(el)) return 'custom'
  const role = el.getAttribute('role')
  const type = (el.getAttribute('type') || '').toLowerCase()
  if (tag === 'a' || role === 'link') return 'link'
  if (tag === 'select' || role === 'combobox') return 'select'
  if (type === 'checkbox' || role === 'checkbox' || role === 'switch')
    return 'checkbox'
  if (type === 'radio' || role === 'radio') return 'radio'
  if (tag === 'input' && ['submit', 'button', 'reset', 'image'].includes(type))
    return 'button'
  if (tag === 'input' || tag === 'textarea' || el.isContentEditable)
    return 'field'
  if (role === 'tab') return 'tab'
  if (role === 'menuitem') return 'menuitem'
  return 'button'
}

const nameOf = (el) => {
  const label = el.getAttribute('aria-label')
  if (clean(label)) return clean(label)
  const by = el.getAttribute('aria-labelledby')
  if (by) {
    // The ids are those of the element's own tree: the document or its shadow root.
    const tree = el.getRootNode()
    const text = by
      .split(/\s+/)
      .map((id) => (tree.getElementById ? tree : document).getElementById(id))
      .filter(Boolean)
      .map((node) => node.textContent)
      .join(' ')
    if (clean(text)) return clean(text)
  }
  if (el.labels && el.labels.length) {
    const text = Array.from(el.labels)
      .map((node) => node.textContent)
      .join(' ')
    if (clean(text)) return clean(text)
  }
  for (const attribute of ['placeholder', 'title', 'alt']) {
    const value = el.getAttribute(attribute)
    if (clean(value)) return clean(value)
  }
  const tag = el.tagName.toLowerCase()
  if (tag === 'input' && ['submit', 'button', 'reset'].includes(el.type))
    return clean(el.value)
  const image = el.querySelector && el.querySelector('img[alt]')
  return clean(el.innerText) || (image ? clean(image.getAttribute('alt')) : '')
}

const factsOf = (el) => ({
  tag: el.tagName.toLowerCase(),
  type: (el.getAttribute('type') || '').toLowerCase(),
  form: !!(el.form || el.closest('form')),
})

// The fields haex-vault filled from the password manager in this document (research R7); this world
// keeps them, the page cannot see or change the set.
const filledFields = (globalThis.haexFilled ||= new WeakSet())
const isSecret = (el) =>
  (el.tagName.toLowerCase() === 'input' && el.type === 'password') ||
  filledFields.has(el)

// What a form would send, for the submit question: name, value, whether it is secret, and the
// kind it declares.
const formElements = Object.getOwnPropertyDescriptor(
  HTMLFormElement.prototype,
  'elements',
).get
const fieldsOf = (el) => {
  const form = el.form || el.closest('form')
  if (!form) return []
  return Array.from(formElements.call(form))
    .filter((field) => field.name && !field.disabled)
    .filter(
      (field) =>
        !['submit', 'button', 'reset', 'image', 'file'].includes(field.type),
    )
    .filter(
      (field) => !['checkbox', 'radio'].includes(field.type) || field.checked,
    )
    .map((field) => [
      field.name,
      String(field.value || ''),
      isSecret(field),
      // What the field declares about its kind, for "does the form send personal data".
      `${field.type || ''} ${field.getAttribute('autocomplete') || ''}`
        .toLowerCase()
        .trim(),
    ])
}
const submitterOf = (el) => {
  const form = el.form || el.closest('form')
  if (!form) return ''
  const submitter = Array.from(formElements.call(form)).find(
    (field) =>
      !field.disabled &&
      ((field.tagName.toLowerCase() === 'button' &&
        ['', 'submit'].includes(
          (field.getAttribute('type') || '').toLowerCase(),
        )) ||
        (field.tagName.toLowerCase() === 'input' &&
          ['submit', 'image'].includes((field.type || '').toLowerCase()))),
  )
  return submitter ? nameOf(submitter) : ''
}

const describe = (el, n, rects) => {
  const kind = kindOf(el)
  const item = {
    n,
    kind,
    name: cut(nameOf(el), MAX_NAME),
    visible: inView(el),
  }
  const secret = isSecret(el)
  if (secret) item.secret = true
  else if (kind === 'field')
    item.value = cut(
      el.isContentEditable ? clean(el.innerText) : el.value || '',
      500,
    )
  else if (kind === 'select' && el.tagName.toLowerCase() === 'select') {
    item.value = el.selectedOptions.length
      ? clean(el.selectedOptions[0].textContent)
      : ''
    item.options = Array.from(el.options)
      .slice(0, 50)
      .map((option) => cut(clean(option.textContent), MAX_NAME))
  }
  if (kind === 'checkbox' || kind === 'radio')
    item.checked =
      el.checked === true || el.getAttribute('aria-checked') === 'true'
  if (el.disabled || el.getAttribute('aria-disabled') === 'true')
    item.disabled = true
  if (el.required || el.getAttribute('aria-required') === 'true')
    item.required = true
  if (kind === 'canvas' || kind === 'media' || kind === 'custom') {
    const r = el.getBoundingClientRect()
    if (r.width > 0 && r.height > 0)
      item.box = {
        x: Math.round(r.left),
        y: Math.round(r.top),
        w: Math.round(r.width),
        h: Math.round(r.height),
      }
  }
  // Where the element is in the view, for the marks of a screenshot.
  if (rects) {
    const r = el.getBoundingClientRect()
    item.rect = { x: r.left, y: r.top, w: r.width, h: r.height }
  }
  // A media element tells where it stands; embed and object have no such state.
  if (kind === 'media' && 'paused' in el && 'currentTime' in el) {
    const seconds = (value) =>
      Number.isFinite(value) ? Math.round(value * 10) / 10 : null
    item.paused = el.paused
    item.time = seconds(el.currentTime)
    item.duration = seconds(el.duration)
    item.muted = el.muted
  }
  item.facts = factsOf(el)
  return item
}

// Whether an element that is no control looks like one: a pointer cursor, a tabindex of 0 or more
// or an onclick, with text or a label of at most 80 characters (research R20). The page's own
// listeners cannot be read from this world, so this is a heuristic.
const looksOperable = (el, style) => {
  const tabindex = parseInt(el.getAttribute('tabindex'), 10)
  return (
    tabindex >= 0 || el.hasAttribute('onclick') || style.cursor === 'pointer'
  )
}

// Whether a limit of the walk below ended it before the end of the page.
let walkCut = false

// Every element of the page in the order of the document, open shadow roots included: the
// controls, the canvas and media elements and the widgets. A closed shadow root cannot be
// reached from any world; the marker's own is one on purpose.
const collect = () => {
  const found = []
  let scanned = 0
  let candidates = 0
  let widgetCount = 0
  const visit = (parent, inside) => {
    for (let el = parent.firstElementChild; el; el = el.nextElementSibling) {
      // A limit ends the walk and says so: what lies behind it has no numbers.
      if (scanned >= MAX_SCAN || found.length >= MAX_ELEMENTS) {
        walkCut = true
        return
      }
      scanned += 1
      const tag = el.localName
      let listed = false
      if (el.matches(OPERABLE)) {
        if (rendered(el)) {
          found.push(el)
          listed = true
        }
      } else if (tag === 'canvas') {
        if (rendered(el)) found.push(el)
      } else if (MEDIA.includes(tag)) {
        // A player without a picture (an audio element, a hidden one) is still one to play.
        found.push(el)
      } else if (
        !inside &&
        // A frame is no widget: a click on it lands in the document inside, whose website the
        // page's own rights do not cover. Its elements are listed from the frame itself.
        tag !== 'iframe' &&
        tag !== 'frame' &&
        widgetCount < MAX_WIDGETS &&
        candidates < MAX_CANDIDATES &&
        el.getClientRects().length
      ) {
        const style = getComputedStyle(el)
        if (
          style.visibility !== 'hidden' &&
          style.display !== 'none' &&
          looksOperable(el, style)
        ) {
          candidates += 1
          const name = clean(nameOf(el))
          if (name && name.length <= MAX_WIDGET_NAME) {
            widgets.add(el)
            found.push(el)
            widgetCount += 1
            listed = true
          }
        }
      }
      // What is inside an element that was listed is part of it: its widgets are not listed.
      if (el.shadowRoot) visit(el.shadowRoot, inside || listed)
      visit(el, inside || listed)
    }
  }
  visit(document, false)
  return found
}

// The file field of an element: the field itself, the field its label belongs to, one inside
// it, or the only one of its form (or page), since a styled button often opens a hidden field.
const fileFieldOf = (el) => {
  const isFile = (node) =>
    node &&
    node.tagName &&
    node.tagName.toLowerCase() === 'input' &&
    (node.getAttribute('type') || '').toLowerCase() === 'file'
  if (isFile(el)) return el
  const label = el.closest && el.closest('label')
  if (label && isFile(label.control)) return label.control
  const inner = el.querySelector && el.querySelector('input[type="file" i]')
  if (inner) return inner
  const scope = el.form || (el.closest && el.closest('form')) || document
  const all = scope.querySelectorAll('input[type="file" i]')
  return all.length === 1 ? all[0] : null
}
// The kinds of input a fill does not write: they take no text.
const NOT_TEXT = [
  'hidden',
  'submit',
  'button',
  'reset',
  'image',
  'file',
  'checkbox',
  'radio',
]
