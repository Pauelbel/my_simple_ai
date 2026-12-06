export type QaRunAttachment = {name:string; type:string; source:string}
export type QaRunStep = {name:string; status?:string; steps?:QaRunStep[]; attachments?:QaRunAttachment[]; statusDetails?:{message?:string}}
export type QaRunTest = {
  id:string; file:string|null; name:string; status:string; before:QaRunStep[]; after:QaRunStep[]; steps:QaRunStep[]
  message?:string|null; trace?:string|null; durationMs?:number|null; attachments:QaRunAttachment[]
}
export type QaRunDetail = {tests:QaRunTest[]; output:string; success:boolean|null; hasReport:boolean; standalone:boolean}
const labels:Record<string,string> = {
  passed:'Прошёл', failed:'Упал', broken:'Ошибка', skipped:'Пропущен', not_run:'Нет результата', unknown:'Неизвестно',
}
export const runStatus = (status:string) => labels[status] ?? labels.unknown
