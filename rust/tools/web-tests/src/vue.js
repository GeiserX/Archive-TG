
const vm = require('node:vm')
const fs = require('node:fs')
vm.runInThisContext(fs.readFileSync(VUE_PATH, 'utf8'))
const REMOVED = []
const node = (tag, text = '') => ({ tag, text, props: {}, children: [], parent: null })
const detach = (child) => {
    if (!child.parent) return
    const list = child.parent.children
    list.splice(list.indexOf(child), 1)
    child.parent = null
}
const renderer = Vue.createRenderer({
    createElement: (tag) => node(tag),
    createText: (text) => node('#text', text),
    createComment: (text) => node('#comment', text),
    setText: (n, text) => { n.text = text },
    setElementText: (n, text) => { n.children = []; n.text = text },
    insert: (child, parent, anchor) => {
        detach(child)
        const at = anchor ? parent.children.indexOf(anchor) : -1
        if (at === -1) parent.children.push(child)
        else parent.children.splice(at, 0, child)
        child.parent = parent
    },
    remove: (child) => { REMOVED.push(child); detach(child) },
    parentNode: (n) => n.parent,
    nextSibling: (n) => {
        if (!n.parent) return null
        const list = n.parent.children
        return list[list.indexOf(n) + 1] || null
    },
    patchProp: (el, key, prev, next) => { el.props[key] = next },
})
// The browser build decodes entities through the DOM; the snippets hold none.
const compile = (template) => Vue.compile(template, { decodeEntities: (s) => s })
const walk = (n, out = []) => { out.push(n); for (const c of n.children) walk(c, out); return out }
const mount = (template, setup) => {
    const root = node('#root')
    renderer.createApp({ setup, render: compile(template) }).mount(root)
    return root
}
