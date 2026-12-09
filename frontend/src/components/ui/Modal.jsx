import { useEffect, useRef, useState } from 'react'
import { m, useAnimation, useReducedMotion } from 'motion/react'
import { DUR_SPRING_MODAL, EASE_SPRING_MODAL } from '../../lib/motion'

// Standard Modal - centered on all devices, with spring entrance
export function Modal({ open, onClose, title, children, style }) {
  const overlayRef = useRef(null)
  const controls = useAnimation()
  const reducedMotion = useReducedMotion()

  useEffect(() => {
    if (!open) return
    controls.start({
      opacity: 1,
      scale: 1,
      y: 0,
      transition: reducedMotion ? { duration: 0.01 } : { duration: DUR_SPRING_MODAL, ease: EASE_SPRING_MODAL },
    })
    const handler = (e) => { if (e.key === 'Escape') onClose() }
    document.addEventListener('keydown', handler)
    return () => document.removeEventListener('keydown', handler)
  }, [open, onClose, controls, reducedMotion])

  useEffect(() => {
    if (!open) return
    const prev = document.activeElement
    const el = overlayRef.current?.querySelector('input, select, textarea, button, [tabindex]')
    el?.focus()
    return () => prev?.focus()
  }, [open])

  if (!open) return null

  return (
    <div ref={overlayRef} style={{
      position: 'fixed', inset: 0, zIndex: 'var(--z-modal)',
      display: 'flex', alignItems: 'center', justifyContent: 'center',
      background: 'rgba(21,20,15,0.35)', backdropFilter: 'blur(4px)',
      padding: 16,
    }} onClick={onClose}>
      <m.div
        animate={controls}
        initial={{ opacity: 0, scale: 0.92, y: 12 }}
        style={{
          background: 'var(--paper-card)', borderRadius: 16, padding: 28,
          width: '100%', maxWidth: 480, maxHeight: '90dvh', overflowY: 'auto',
          border: '1px solid var(--line)', boxShadow: '0 24px 80px rgba(21,20,15,0.2)',
          ...style,
        }} onClick={e => e.stopPropagation()}>
        <div className="spread-mb20" >
          <h2 className="h-600-18" >{title}</h2>
          <button onClick={onClose} style={{ background: 'none', border: 'none', fontSize: 20, cursor: 'pointer', color: 'var(--ink-mute)', padding: 4 }}>✕</button>
        </div>
        {children}
      </m.div>
    </div>
  )
}

// Responsive modal - centered on desktop, bottom sheet on mobile, with spring entrance
export function ResponsiveModal({ open, onClose, title, children, style }) {
  const overlayRef = useRef(null)
  const controls = useAnimation()
  const [isMobile, setIsMobile] = useState(false)
  const reducedMotion = useReducedMotion()

  useEffect(() => {
    if (!open) return
    controls.start({
      opacity: 1,
      scale: 1,
      y: isMobile ? 0 : 0,
      transition: reducedMotion ? { duration: 0.01 } : { duration: DUR_SPRING_MODAL, ease: EASE_SPRING_MODAL },
    })
    const checkMobile = () => setIsMobile(window.innerWidth < 640)
    checkMobile()
    window.addEventListener('resize', checkMobile)
    return () => window.removeEventListener('resize', checkMobile)
  }, [open, isMobile, controls, reducedMotion])

  useEffect(() => {
    if (!open) return
    const handler = (e) => { if (e.key === 'Escape') onClose() }
    document.addEventListener('keydown', handler)
    return () => document.removeEventListener('keydown', handler)
  }, [open, onClose])

  useEffect(() => {
    if (!open) return
    const prev = document.activeElement
    const el = overlayRef.current?.querySelector('input, select, textarea, button, [tabindex]')
    el?.focus()
    return () => prev?.focus()
  }, [open])

  if (!open) return null

  return (
    <div ref={overlayRef} style={{
      position: 'fixed', inset: 0, zIndex: 'var(--z-modal)',
      display: 'flex', alignItems: isMobile ? 'flex-end' : 'center', justifyContent: 'center',
      background: 'rgba(21,20,15,0.35)', backdropFilter: 'blur(4px)',
      padding: isMobile ? 0 : 16,
    }} onClick={onClose}>
      <m.div
        animate={controls}
        initial={{ opacity: 0, scale: isMobile ? 1 : 0.92, y: isMobile ? 24 : 12 }}
        style={{
          background: 'var(--paper-card)', borderRadius: isMobile ? '16px 16px 0 0' : 16, padding: 28,
          width: '100%', maxWidth: isMobile ? '100%' : 480, maxHeight: isMobile ? '85dvh' : '90dvh', overflowY: 'auto',
          border: '1px solid var(--line)', boxShadow: '0 24px 80px rgba(21,20,15,0.2)',
          ...style,
        }} onClick={e => e.stopPropagation()}>
        <div className="spread-mb20" >
          <h2 className="h-600-18" >{title}</h2>
          <button onClick={onClose} style={{ background: 'none', border: 'none', fontSize: 20, cursor: 'pointer', color: 'var(--ink-mute)', padding: 4 }}>✕</button>
        </div>
        {children}
      </m.div>
    </div>
  )
}

export default Modal