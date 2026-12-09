// 3D Interactive Coral Coin Badge (from Stitch refinement)
// Cursor-tracking 3D tilt + happy bounce on click
// Respects prefers-reduced-motion

import { useRef, useState, useEffect } from 'react'

export function CoinBadge({ 
  children = 'SF',
  className = '',
  onClick,
  size = 48,
  ariaLabel = 'Sampada Finance'
}) {
  const ref = useRef(null)
  const [tilt, setTilt] = useState({ x: 0, y: 0 })
  const [bouncing, setBouncing] = useState(false)
  const reducedMotion = typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches

  useEffect(() => {
    const el = ref.current
    if (!el || reducedMotion) return

    const handleMove = (e) => {
      const rect = el.getBoundingClientRect()
      const centerX = rect.left + rect.width / 2
      const centerY = rect.top + rect.height / 2
      const deltaX = (e.clientX - centerX) / (rect.width / 2)
      const deltaY = (e.clientY - centerY) / (rect.height / 2)
      setTilt({ x: Math.max(-12, Math.min(12, deltaY * 12)), y: Math.max(-12, Math.min(12, deltaX * 12)) })
    }
    const handleLeave = () => setTilt({ x: 0, y: 0 })

    el.addEventListener('mousemove', handleMove)
    el.addEventListener('mouseleave', handleLeave)
    return () => { el.removeEventListener('mousemove', handleMove); el.removeEventListener('mouseleave', handleLeave) }
  }, [reducedMotion])

  const handleClick = (e) => {
    if (!reducedMotion && !bouncing) {
      setBouncing(true)
      setTimeout(() => setBouncing(false), 550)
    }
    onClick?.(e)
  }

  const style = {
    width: size,
    height: size,
    borderRadius: '50%',
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    cursor: onClick ? 'pointer' : 'default',
    background: 'radial-gradient(circle at 30% 25%, #f59484 0%, #ed6f5c 52%, #c94e3c 100%)',
    boxShadow: `
      inset 0 2px 3px rgba(255, 255, 255, 0.45),
      inset 0 -3px 5px rgba(97, 7, 2, 0.35),
      0 4px 10px -2px rgba(165, 58, 44, 0.35)
    `,
    transformStyle: 'preserve-3d',
    transition: reducedMotion ? 'none' : 'transform 0.14s ease-out',
    willChange: 'transform',
    transform: reducedMotion ? 'none' : `perspective(600px) rotateX(${tilt.x}deg) rotateY(${tilt.y}deg)${bouncing ? ' scale(1.14) translateY(-3px)' : ''}`,
  }

  return (
    <div
      ref={ref}
      className={`sf-coin-badge ${className}`}
      style={style}
      onClick={handleClick}
      role={onClick ? 'button' : undefined}
      tabIndex={onClick ? 0 : undefined}
      aria-label={ariaLabel}
      onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); handleClick(e); } }}
    >
      <span className="sf-coin-pupil" style={{ fontWeight: 800, fontSize: size * 0.35, color: '#fff', textShadow: '0 1px 2px rgba(97,7,2,0.4)' }}>
        {children}
      </span>
    </div>
  )
}

export default CoinBadge