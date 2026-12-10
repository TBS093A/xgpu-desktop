import React from 'react';

export default function XgpuCube() {
  return (
    <div className="xgpu-cube-scene" aria-hidden="true">
      <div className="xgpu-cube">
        <div className="face front" />
        <div className="face back" />
        <div className="face right" />
        <div className="face left" />
        <div className="face top" />
        <div className="face bottom" />
      </div>
    </div>
  );
}
