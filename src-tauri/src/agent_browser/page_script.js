// The page script of the agent browser (spec 065, research R4, R10, R12). It runs in haex-vault's own
// isolated world, so the page can neither call nor replace it; it sees the same DOM. It returns
// the page's title, address, readable text (the main content first) and the operable elements,
// numbered in document order. Password fields never report a value. Rust cuts the result
// (read.rs) and decides from each element's facts whether a click submits (submit.rs); this
// script only bounds what it hands over. For clicking, typing and choosing it finds the element
// of a number, brings it into view and reports where it is (act.rs).
// The limits and the helpers that find, name and describe elements are in page_elements.js; Rust
// puts that file in front of this one inside one function and calls `haexPage`, so nothing here
// calls it.
/* global MAX_TEXT, MAX_NAME, clean, cut, rendered, kindOf, nameOf, factsOf, filledFields, isSecret, fieldsOf, submitterOf, describe, walkCut, collect, fileFieldOf, NOT_TEXT */
// eslint-disable-next-line no-unused-vars
function haexPage(args) {
  // What the consent script found in this document (research R23); `off` when it is not there.
  if (args.consentState)
    return {
      state: globalThis.__haexConsent ? globalThis.__haexConsent.state : 'off',
    }
  const operable = collect()

  if (args.scrollBy) {
    scrollBy(0, args.scrollBy * Math.round(innerHeight * 0.8))
    return { scrolled: true }
  }
  if (args.hrefOf !== undefined && args.hrefOf !== null) {
    const el = operable[args.hrefOf - 1]
    if (!el || !el.href) return { gone: true }
    return { href: String(el.href), url: location.href }
  }
  if (args.scrollTo !== undefined && args.scrollTo !== null) {
    const el = operable[args.scrollTo - 1]
    if (!el) return { gone: true }
    el.scrollIntoView({ block: 'center' })
    return { scrolled: true }
  }

  const numbered = (n) => {
    const el = operable[n - 1]
    if (el) el.scrollIntoView({ block: 'center', inline: 'center' })
    return el
  }

  // Where an element is and what it is, for the question before an action on it.
  const targetInfo = (el) => {
    const r = el.getBoundingClientRect()
    return {
      x: r.left + r.width / 2,
      y: r.top + r.height / 2,
      kind: kindOf(el),
      name: cut(nameOf(el), MAX_NAME),
      facts: factsOf(el),
      fields: fieldsOf(el),
      defaultSubmit: submitterOf(el),
      formAutocomplete:
        (el.form || el.closest('form'))?.getAttribute('autocomplete') || '',
      // Keys and clicks on a frame go to the document inside it, which may be another website
      // than the url below; the caller refuses instead of judging it by this page.
      frame: ['IFRAME', 'FRAME'].includes(el.tagName),
      url: location.href,
    }
  }

  // The element under a point of the view, as the element a click there would operate: the deepest
  // element at the point (through open shadow roots), then the nearest one of the list that holds
  // it. A point with no listed element says so (`none`); a frame below the point is for the caller
  // to enter. The point is not moved and the page is not scrolled; the facts are those of a target.
  if (args.at) {
    let el = document.elementFromPoint(args.at.x, args.at.y)
    while (el && el.shadowRoot) {
      const inner = el.shadowRoot.elementFromPoint(args.at.x, args.at.y)
      if (!inner || inner === el) break
      el = inner
    }
    const numberOf = new Map(operable.map((listed, i) => [listed, i + 1]))
    for (
      let node = el;
      node;
      node = node.parentElement || node.getRootNode().host
    ) {
      if (numberOf.has(node)) {
        return {
          ...targetInfo(node),
          x: args.at.x,
          y: args.at.y,
          n: numberOf.get(node),
        }
      }
    }
    return { none: true, x: args.at.x, y: args.at.y, url: location.href }
  }

  if (args.target !== undefined && args.target !== null) {
    const el = numbered(args.target)
    if (!el) return { gone: true }
    return targetInfo(el)
  }
  // Gives element `focusElement` the keyboard focus without selecting its text and without moving
  // the page more than the focus does; the same facts as a target.
  if (args.focusElement !== undefined && args.focusElement !== null) {
    const el = numbered(args.focusElement)
    if (!el) return { gone: true }
    el.focus()
    return targetInfo(el)
  }
  // The element that has the keyboard focus, following open shadow roots down; the same facts as
  // a target, without moving the page. A key press is checked as the element it goes to.
  if (args.active) {
    let el = document.activeElement
    while (el && el.shadowRoot && el.shadowRoot.activeElement)
      el = el.shadowRoot.activeElement
    if (!el || el === document.body || el === document.documentElement)
      return { none: true, url: location.href }
    return targetInfo(el)
  }
  // The point a wheel turns over (the middle of element `probe.element`, else of the view) and
  // where the document and the nearest scroller under that point are now, so the caller can tell
  // whether the wheel moved anything.
  if (args.probe) {
    let x = innerWidth / 2
    let y = innerHeight / 2
    if (args.probe.element !== undefined && args.probe.element !== null) {
      const el = numbered(args.probe.element)
      if (!el) return { gone: true }
      const r = el.getBoundingClientRect()
      x = Math.min(Math.max(r.left + r.width / 2, 0), innerWidth - 1)
      y = Math.min(Math.max(r.top + r.height / 2, 0), innerHeight - 1)
    } else if (args.probe.x !== undefined && args.probe.x !== null) {
      x = args.probe.x
      y = args.probe.y
    }
    let scroller = document.elementFromPoint(x, y)
    while (scroller && scroller.shadowRoot) {
      const inner = scroller.shadowRoot.elementFromPoint(x, y)
      if (!inner || inner === scroller) break
      scroller = inner
    }
    while (scroller && scroller !== document.documentElement) {
      const style = getComputedStyle(scroller)
      const scrolls = (overflow, size, client) =>
        ['auto', 'scroll'].includes(overflow) && size > client
      if (
        scrolls(
          style.overflowY,
          scroller.scrollHeight,
          scroller.clientHeight,
        ) ||
        scrolls(style.overflowX, scroller.scrollWidth, scroller.clientWidth)
      )
        break
      scroller = scroller.parentElement
    }
    const inner =
      scroller && scroller !== document.documentElement
        ? [scroller.scrollLeft, scroller.scrollTop]
        : []
    return {
      x,
      y,
      size: [innerWidth, innerHeight],
      pos: [Math.round(scrollX), Math.round(scrollY), ...inner.map(Math.round)],
    }
  }
  // What an agent does to a player (`browser.media`): haex-vault's world calls the element's own
  // methods, so the page's replacements of them are not used.
  if (args.media) {
    // The document the question was about: an element number means another one on another page.
    if (args.media.url !== undefined && location.href !== args.media.url)
      return { gone: true }
    const el = operable[args.media.element - 1]
    if (!el) return { gone: true }
    if (!('paused' in el && 'currentTime' in el)) return { notMedia: true }
    const play = HTMLMediaElement.prototype.play
    const pause = HTMLMediaElement.prototype.pause
    switch (args.media.action) {
      case 'play': {
        // The promise rejects when nothing can be played; the page then simply stays paused.
        const started = play.call(el)
        if (started && started.catch) started.catch(() => {})
        break
      }
      case 'pause':
        pause.call(el)
        break
      case 'seek': {
        const limit = Number.isFinite(el.duration) ? el.duration : Infinity
        el.currentTime = Math.min(Math.max(args.media.to, 0), limit)
        break
      }
      case 'mute':
        el.muted = true
        break
      case 'unmute':
        el.muted = false
        break
      default:
        return { badAction: true }
    }
    return { done: true }
  }
  if (args.focus !== undefined && args.focus !== null) {
    const el = numbered(args.focus)
    if (!el) return { gone: true }
    const kind = kindOf(el)
    if (kind !== 'field') return { kind, notField: true }
    el.focus()
    if (typeof el.select === 'function') el.select()
    else {
      const range = document.createRange()
      range.selectNodeContents(el)
      getSelection().removeAllRanges()
      getSelection().addRange(range)
    }
    return {
      kind,
      name: cut(nameOf(el), MAX_NAME),
      facts: factsOf(el),
      secret: isSecret(el),
      url: location.href,
    }
  }
  if (args.formOf !== undefined && args.formOf !== null) {
    const el = operable[args.formOf - 1]
    if (!el) return { gone: true }
    return {
      fields: fieldsOf(el),
      form: factsOf(el).form,
      defaultSubmit: submitterOf(el),
      formAutocomplete:
        (el.form || el.closest('form'))?.getAttribute('autocomplete') || '',
    }
  }
  if (args.fileOf !== undefined && args.fileOf !== null) {
    const el = numbered(args.fileOf)
    if (!el) return { gone: true }
    const field = fileFieldOf(el)
    if (!field) return { notFile: true }
    return {
      name: cut(nameOf(el) || nameOf(field), MAX_NAME),
      field: cut(field.getAttribute('name') || '', MAX_NAME),
      url: location.href,
    }
  }
  if (args.fileElement !== undefined && args.fileElement !== null) {
    const el = operable[args.fileElement - 1]
    return el ? fileFieldOf(el) : null
  }
  // The fields a fill may write: the inputs of a form that take text, in document order. `form`
  // is the number of an element of the form; without one, the form with a password field, else the
  // page.
  const fillable = (form) => {
    let scope
    if (form !== undefined && form !== null) {
      const el = operable[form - 1]
      if (!el) return null
      scope = el.form || (el.closest && el.closest('form')) || document
    } else {
      const password = document.querySelector('input[type="password" i]')
      scope =
        (password && (password.form || password.closest('form'))) || document
    }
    return Array.from(scope.querySelectorAll('input'))
      .filter(
        (el) =>
          !NOT_TEXT.includes((el.getAttribute('type') || '').toLowerCase()),
      )
      .filter((el) => rendered(el) && !el.disabled && !el.readOnly)
      .slice(0, 50)
  }
  if (args.fillFields !== undefined) {
    const fields = fillable(args.fillFields)
    if (!fields) return { gone: true }
    return {
      url: location.href,
      fields: fields.map((el) => ({
        inputType: (el.getAttribute('type') || 'text').toLowerCase(),
        name: el.getAttribute('name') || '',
        id: el.id || '',
        autocomplete: el.getAttribute('autocomplete') || '',
        placeholder: el.getAttribute('placeholder') || '',
      })),
      // For the user's question only (entry fill); never part of the mapping.
      labels: fields.map((el) => cut(nameOf(el), MAX_NAME)),
    }
  }
  if (args.fill !== undefined && args.fill !== null) {
    if (location.href !== args.fill.url)
      return { changed: true, url: location.href }
    const fields = fillable(args.fill.form)
    if (!fields) return { gone: true }
    const factsOfFillable = (el) => ({
      inputType: (el.getAttribute('type') || 'text').toLowerCase(),
      name: el.getAttribute('name') || '',
      id: el.id || '',
      autocomplete: el.getAttribute('autocomplete') || '',
      placeholder: el.getAttribute('placeholder') || '',
    })
    const currentFacts = fields.map(factsOfFillable)
    const expectedFacts = args.fill.fields
    if (
      currentFacts.length !== expectedFacts.length ||
      currentFacts.some((field, index) =>
        Object.keys(field).some(
          (key) => field[key] !== expectedFacts[index][key],
        ),
      )
    ) {
      return { changed: true, url: location.href }
    }
    const setValue = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      'value',
    ).set
    const filled = []
    for (const [index, value] of args.fill.values) {
      const el = fields[index]
      if (!el) continue
      el.focus()
      setValue.call(el, value)
      el.dispatchEvent(new Event('input', { bubbles: true }))
      el.dispatchEvent(new Event('change', { bubbles: true }))
      filledFields.add(el)
      const n = operable.indexOf(el)
      if (n >= 0) filled.push(n + 1)
    }
    return { filled, url: location.href }
  }
  // A new password (browser.credentials.create, research R7): the password field of element
  // `element` and the next password field of its form, the repeat field, if it is empty or haex-vault's.
  // Without a value it only reports; an empty value empties both again.
  if (args.newPassword !== undefined && args.newPassword !== null) {
    if (
      args.newPassword.url !== undefined &&
      args.newPassword.url !== null &&
      location.href !== args.newPassword.url
    )
      return { changed: true, url: location.href }
    const el = operable[args.newPassword.element - 1]
    if (!el) return { gone: true }
    if (el.tagName.toLowerCase() !== 'input' || el.type !== 'password')
      return { notPassword: true, url: location.href }
    const value = args.newPassword.value
    if (value === undefined || value === null) return { url: location.href }
    const scope = el.form || el.closest('form')
    const repeat = scope
      ? Array.from(scope.querySelectorAll('input[type="password" i]')).find(
          (other) =>
            other !== el &&
            el.compareDocumentPosition(other) &
              Node.DOCUMENT_POSITION_FOLLOWING &&
            rendered(other) &&
            !other.disabled &&
            !other.readOnly &&
            (other.value === '' || filledFields.has(other)),
        )
      : null
    const setValue = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      'value',
    ).set
    const filled = []
    for (const field of repeat ? [el, repeat] : [el]) {
      field.focus()
      setValue.call(field, value)
      field.dispatchEvent(new Event('input', { bubbles: true }))
      field.dispatchEvent(new Event('change', { bubbles: true }))
      filledFields.add(field)
      const n = operable.indexOf(field)
      if (n >= 0) filled.push(n + 1)
    }
    return { filled, url: location.href }
  }
  if (args.choose !== undefined && args.choose !== null) {
    const el = numbered(args.choose)
    if (!el) return { gone: true }
    if (el.tagName.toLowerCase() !== 'select') return { notSelect: true }
    const wanted = clean(String(args.value)).toLowerCase()
    const option = Array.from(el.options).find(
      (o) =>
        o.value === args.value || clean(o.textContent).toLowerCase() === wanted,
    )
    if (!option) return { noOption: true }
    el.value = option.value
    el.dispatchEvent(new Event('input', { bubbles: true }))
    el.dispatchEvent(new Event('change', { bubbles: true }))
    return {
      chosen: clean(option.textContent),
      name: cut(nameOf(el), MAX_NAME),
      url: location.href,
    }
  }

  let root = null
  if (args.section !== undefined && args.section !== null) {
    const el = operable[args.section - 1]
    if (!el) return { gone: true }
    root =
      el.closest(
        'section, article, form, fieldset, li, tr, table, nav, aside, main',
      ) ||
      el.parentElement ||
      el
  }

  let text
  if (args.noText) {
    // The elements of a frame are wanted, not its words.
    text = ''
  } else if (root) {
    text = root.innerText || ''
  } else {
    const body = document.body ? document.body.innerText || '' : ''
    const main = document.querySelector('main, [role="main"], article')
    const mainText = main && main !== document.body ? main.innerText || '' : ''
    text = mainText ? mainText + '\n\n' + body.replace(mainText, '') : body
  }
  text = text
    .replace(/\n{3,}/g, '\n\n')
    .trim()
    .slice(0, MAX_TEXT)

  // Shadow-including: the controls in the shadow roots under `root` belong to it too.
  const within = (el) => {
    for (let node = el; node; node = node.parentNode || node.host)
      if (node === root) return true
    return false
  }
  const scope = root ? within : () => true
  const elements = []
  operable.forEach((el, index) => {
    if (scope(el)) elements.push(describe(el, index + 1, args.rects))
  })

  // The marker's prefix on the title is haex-vault's, not the page's.
  const marker = globalThis.__haexMarker
  let title = document.title || ''
  if (marker && title.startsWith(marker.prefix))
    title = title.slice(marker.prefix.length)

  // `total` is how many numbers this document has, so that the numbers of its frames go on after
  // them even when `section` shows only some of the elements.
  return {
    title,
    url: location.href,
    text,
    elements,
    total: operable.length,
    // The walk stopped at a limit: elements behind it are not numbered.
    scanLimit: walkCut,
  }
}
