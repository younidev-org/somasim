// Renders VTK-derived cell frames as a single instanced Three.js mesh.

import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import type { Frame } from "./types";

const palette = ["#51cbbf", "#eeb37b", "#a8adff", "#f09eae", "#9bd083"];
export const populationColor = (index: number) =>
  palette[index] ?? `hsl(${(index * 137.508) % 360}, 65%, 65%)`;

interface View {
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  controls: OrbitControls;
  geometry: THREE.SphereGeometry;
  material: THREE.MeshStandardMaterial;
  render: () => void;
}

export function CellViewer({ frame, active }: { frame: Frame | null; active: boolean }) {
  const mount = useRef<HTMLDivElement>(null);
  const view = useRef<View | null>(null);
  const bounds = useRef<THREE.Sphere | null>(null);
  const fittedRadius = useRef(0);
  const autoFit = useRef(true);

  function fitCells() {
    const current = view.current;
    const sphere = bounds.current;
    if (!current || !sphere) return;
    const { camera, controls, render } = current;
    const vertical = THREE.MathUtils.degToRad(camera.fov / 2);
    const angle = Math.min(vertical, Math.atan(Math.tan(vertical) * camera.aspect));
    const direction = camera.position.clone().sub(controls.target).normalize();
    camera.position.copy(sphere.center).addScaledVector(direction, sphere.radius * 1.15 / Math.sin(angle));
    controls.target.copy(sphere.center);
    controls.update();
    fittedRadius.current = sphere.radius;
    render();
  }
  const [error, setError] = useState("");

  useEffect(() => {
    const host = mount.current;
    if (!host) return;
    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    } catch {
      setError("WebGL is unavailable. Counts and exports are still available.");
      return;
    }

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(42, 1, 0.01, 10_000_000);
    camera.position.set(160, 120, 200);
    const controls = new OrbitControls(camera, renderer.domElement);
    const render = () => renderer.render(scene, camera);
    controls.addEventListener("change", render);
    controls.addEventListener("start", () => { autoFit.current = false; });
    const key = new THREE.DirectionalLight(0xfff3de, 2.7);
    key.position.set(3, 7, 6);
    scene.add(new THREE.HemisphereLight(0xa5dfff, 0x252d4e, 1.8), key);
    renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    host.appendChild(renderer.domElement);
    const resize = new ResizeObserver(() => {
      camera.aspect = host.clientWidth / Math.max(host.clientHeight, 1);
      camera.updateProjectionMatrix();
      renderer.setSize(host.clientWidth, host.clientHeight);
      if (autoFit.current) fitCells();
      render();
    });
    resize.observe(host);
    const geometry = new THREE.SphereGeometry(0.5, 12, 8);
    const material = new THREE.MeshStandardMaterial({ roughness: 0.85 });
    view.current = { scene, camera, controls, geometry, material, render };

    return () => {
      view.current = null;
      resize.disconnect();
      controls.dispose();
      geometry.dispose();
      material.dispose();
      renderer.dispose();
      renderer.domElement.remove();
    };
  }, []);

  useEffect(() => {
    bounds.current = null;
    const current = view.current;
    if (!current || !frame?.cells.length) return;
    const { scene, geometry, material, render } = current;
    const mesh = new THREE.InstancedMesh(geometry, material, frame.cells.length);
    const transform = new THREE.Object3D();
    const color = new THREE.Color();
    const arrestedColor = new THREE.Color("#152f43");
    const extent = new THREE.Box3();
    const cellBounds = new THREE.Box3();
    const size = new THREE.Vector3();
    frame.cells.forEach((cell, index) => {
      transform.position.fromArray(cell.position_um);
      transform.scale.setScalar(cell.diameter_um);
      transform.updateMatrix();
      mesh.setMatrixAt(index, transform.matrix);
      color.set(populationColor(cell.population));
      if (cell.arrested) color.lerp(arrestedColor, 0.58);
      mesh.setColorAt(index, color);
      size.setScalar(cell.diameter_um);
      extent.union(cellBounds.setFromCenterAndSize(transform.position, size));
    });
    mesh.instanceMatrix.needsUpdate = true;
    if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true;
    scene.add(mesh);
    bounds.current = extent.getBoundingSphere(new THREE.Sphere());
    if (autoFit.current && bounds.current.radius > fittedRadius.current * 1.25) fitCells();
    render();
    return () => {
      scene.remove(mesh);
      mesh.dispose();
      render();
    };
  }, [frame]);

  return (
    <div className="viewport">
      <div className="canvas-host" ref={mount} role="img" aria-label="3D view of cell positions" />
      {error && <p className="viewport-message">{error}</p>}
      {!error && !frame?.cells.length && (
        <div className="viewport-message">
          <strong>{frame ? "No cells at this step" : active ? "Preparing snapshots" : "Ready to simulate"}</strong>
          {!frame && <p>{active ? "Playback opens when this run finishes." : "Run the selected experiment or open a saved run."}</p>}
        </div>
      )}
      {frame && frame.cells.length > 0 && !error && <div className="viewport-tools">
        <span>Drag to orbit · Scroll to zoom</span>
        <button onClick={() => { autoFit.current = true; fitCells(); }}>Fit cells</button>
      </div>}
    </div>
  );
}
