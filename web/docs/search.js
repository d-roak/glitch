const input = document.querySelector("#search")
const status = document.querySelector("#status")
const results = document.querySelector("#results")
let index

input.addEventListener("input", async () => {
  const query = input.value.toLowerCase().trim()
  results.replaceChildren()
  status.textContent = ""
  if (!query) return
  try {
    index ??= fetch("/docs/search.json").then(response => {
      if (!response.ok) throw new Error("Search index unavailable")
      return response.json()
    }).catch(error => {
      index = undefined
      throw error
    })
    const pages = await index
    if (input.value.toLowerCase().trim() !== query) return
    const terms = query.split(/\s+/)
    const matches = pages.filter(({ title, description, body }) => {
      const text = `${title} ${description} ${body}`.toLowerCase()
      return terms.every(term => text.includes(term))
    })
    status.textContent = matches.length === 1 ? "1 result" : `${matches.length} results`
    results.replaceChildren(...matches.map(({ title, url }) => {
      const row = document.createElement("li")
      const link = document.createElement("a")
      link.href = url
      link.textContent = title
      row.append(link)
      return row
    }))
  } catch {
    if (input.value.toLowerCase().trim() === query) status.textContent = "Search is unavailable. Use the guide navigation."
  }
})
