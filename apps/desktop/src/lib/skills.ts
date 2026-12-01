import { invoke } from '@tauri-apps/api/core'

export type Skill = { id: string; name: string; description: string }
export const listSkills = () => invoke<Skill[]>('list_skills')
export const readSkill = (id: string) => invoke<string>('read_skill', { id })
export const saveSkill = ({ id, name, description }: Skill, body: string) =>
  invoke('save_skill', { id, metadata: { name, description }, body })

export function skillCatalog(prompt: string, skills: Skill[], includeFallback = false) {
  const normalize = (text: string) => text.toLowerCase().replaceAll('ё', 'е')
  const words = (text: string) => normalize(text).match(/[\p{L}\p{N}]{4,}/gu) ?? []
  const query = normalize(prompt)
  const terms = [...new Set(words(prompt))]
  const ranked = skills.map((skill) => {
    const candidates = words(skill.name + ' ' + skill.description)
    const score = (query.includes(normalize(skill.name)) ? 100 : 0)
      + terms.filter(term => candidates.some(word => word.slice(0, 4) === term.slice(0, 4))).length
    return { skill, score }
  }).sort((left, right) => right.score - left.score)
  const matches = ranked.filter(item => item.score > 0)
  const shortlist = matches.length ? matches.slice(0, 10) : includeFallback ? ranked.slice(0, 5) : []
  return shortlist
    .map(({ skill }, index) => ({ ...skill, ref: 's' + (index + 1) }))
}
