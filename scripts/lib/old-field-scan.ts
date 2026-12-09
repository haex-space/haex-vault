// The scanner behind `pnpm check:fields`: finds the older field kinds (`ShadcnInput`, `ShadcnTextarea`,
// `ShadcnSelect`, a bare `<input>`, `<textarea>` or `<select>`) in one `.vue` source by parsing its
// template with the SFC compiler.
import { parse } from 'vue/compiler-sfc'

/** `<input type=...>` that is not a text field. */
const NON_TEXT_INPUT = new Set([
  'radio',
  'checkbox',
  'range',
  'file',
  'color',
  'hidden',
  'button',
  'submit',
  'reset',
])

type Hit = { tag: string; line: number }

// The compiler's node shapes are structural; only what is read here is typed.
type Node = {
  type: number
  tag?: string
  props?: Prop[]
  children?: Node[]
  loc: { start: { line: number } }
}
type Prop = {
  type: number
  name?: string
  value?: { content: string }
  arg?: { content?: string }
}

const OLD_COMPONENT =
  /^(Shadcn(Input|Textarea|Select)|shadcn-(input|textarea|select))$/

function isOldField(node: Node): boolean {
  const tag = node.tag ?? ''
  if (OLD_COMPONENT.test(tag)) return true
  if (tag === 'textarea' || tag === 'select') return true
  if (tag !== 'input') return false
  for (const prop of node.props ?? []) {
    // 6 = attribute, 7 = directive (`:type="..."` cannot be checked, so it counts as a text field)
    if (prop.type === 6 && prop.name === 'type') {
      return !NON_TEXT_INPUT.has(prop.value?.content ?? '')
    }
  }
  return true
}

/** The older field kinds in one `.vue` source, by tag and line. */
export function findOldFields(source: string, filename = 'x.vue'): Hit[] {
  const ast = parse(source, { filename }).descriptor.template?.ast as
    Node | undefined
  const hits: Hit[] = []
  const walk = (node: Node) => {
    if (node.type === 1 && isOldField(node)) {
      hits.push({ tag: node.tag ?? '', line: node.loc.start.line })
    }
    for (const child of node.children ?? []) walk(child)
  }
  if (ast) walk(ast)
  return hits
}
