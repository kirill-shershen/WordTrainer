import { useEffect, useState } from 'react'
import { api, type DayCount, type Deck, type Stats as Data } from './api'
import { MODES } from './study/Study'
import { attempt } from './ui'

// The date comes without a time: noon prevents a shift to the next or previous day.
const day = (date: string) =>
  new Date(`${date}T12:00:00`).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })

function Bars(props: { title: string; data: DayCount[] }) {
  const { data } = props
  const max = Math.max(...data.map((d) => d.count))
  const [active, setActive] = useState<number | null>(null)
  const shown = active === null ? null : data[active]
  return (
    <figure className="chart">
      <figcaption>
        <b>{props.title}</b>
        <span className="muted">
          {shown ? `${day(shown.date)}: ${shown.count}` : `Total: ${data.reduce((n, d) => n + d.count, 0)}`}
        </span>
      </figcaption>
      <div className="plot" aria-hidden="true" onMouseLeave={() => setActive(null)}>
        {max > 0 && <span className="max">{max}</span>}
        {data.map((d, i) => (
          <div key={d.date} className={i === active ? 'slot active' : 'slot'} onMouseEnter={() => setActive(i)}>
            <div className="bar" style={{ height: max ? `${(d.count / max) * 100}%` : 0 }} />
          </div>
        ))}
      </div>
      <div className="axis muted" aria-hidden="true">
        <span>{day(data[0].date)}</span>
        <span>{day(data[data.length - 1].date)}</span>
      </div>
      <details>
        <summary>Table</summary>
        <table>
          <tbody>
            {data.map((d) => (
              <tr key={d.date}>
                <th scope="row">{day(d.date)}</th>
                <td>{d.count}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </figure>
  )
}

export function Stats(props: { decks: Deck[]; version: number }) {
  const [deckId, setDeckId] = useState<number | null>(null)
  const [data, setData] = useState<Data | null>(null)
  useEffect(() => {
    void attempt(async () => setData(await api.stats(deckId)))
  }, [deckId, props.version])

  const percent = (correct: number, total: number) => (total ? `${Math.round((correct / total) * 100)}%` : '—')
  const sum = (key: 'total' | 'correct') => data?.modes.reduce((n, m) => n + m[key], 0) ?? 0
  return (
    <section className="page">
      <div className="toolbar">
        <h1>Statistics</h1>
        <select
          aria-label="Deck"
          value={deckId ?? ''}
          onChange={(e) => setDeckId(e.target.value ? Number(e.target.value) : null)}
        >
          <option value="">All decks</option>
          {props.decks.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name}
            </option>
          ))}
        </select>
      </div>
      {data && (
        <>
          <h2>Correct answers in 30 days</h2>
          <div className="tiles">
            <div>
              <small>All modes</small>
              <b>{percent(sum('correct'), sum('total'))}</b>
              <small>answers: {sum('total')}</small>
            </div>
            {(Object.keys(MODES) as (keyof typeof MODES)[]).map((mode) => {
              const m = data.modes.find((x) => x.mode === mode)
              return (
                <div key={mode}>
                  <small>{MODES[mode]}</small>
                  <b>{percent(m?.correct ?? 0, m?.total ?? 0)}</b>
                  <small>answers: {m?.total ?? 0}</small>
                </div>
              )
            })}
          </div>
          <Bars title="Reviews in 30 days" data={data.history} />
          <Bars title="To review in the next 14 days" data={data.forecast} />
        </>
      )}
    </section>
  )
}
