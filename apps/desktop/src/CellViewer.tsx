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
}

export function CellViewer({ frame }: { frame: Frame | null }) {
  const mount = useRef<HTMLDivElement>(null);
  const view = useRef<View | null>(null);
  const fitted = useRef(false);
  const [error, setError] = useState("");

  useEffect(() => {
    const host = mount.current;
    if (!host) return;
    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true });
    } catch {
      setError("WebGL is unavailable. Counts and exports are still available.");
      return;
    }

    const scene = new THREE.Scene();
    scene.background = new THREE.Color("#101e2b");
    const camera = new THREE.PerspectiveCamera(42, 1, 0.01, 10_000_000);
    camera.position.set(160, 120, 200);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    const key = new THREE.DirectionalLight(0xfff3de, 2.7);
    key.position.set(3, 7, 6);
    scene.add(new THREE.HemisphereLight(0xa5dfff, 0x252d4e, 1.8), key);
    renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    host.appendChild(renderer.domElement);
    const resize = new ResizeObserver(() => {
      camera.aspect = host.clientWidth / Math.max(host.clientHeight, 1);
      camera.updateProjectionMatrix();
      renderer.setSize(host.clientWidth, host.clientHeight);
    });
    resize.observe(host);
    const geometry = new THREE.SphereGeometry(0.5, 12, 8);
    const material = new THREE.MeshStandardMaterial({ roughness: 0.85 });
    view.current = { scene, camera, controls, geometry, material };
    renderer.setAnimationLoop(() => {
      controls.update();
      renderer.render(scene, camera);
    });

    return () => {
      view.current = null;
      resize.disconnect();
      renderer.setAnimationLoop(null);
      controls.dispose();
      geometry.dispose();
      material.dispose();
      renderer.dispose();
      renderer.domElement.remove();
    };
  }, []);

  useEffect(() => {
    const active = view.current;
    if (!active || !frame?.cells.length) return;
    const { scene, camera, controls, geometry, material } = active;
    const mesh = new THREE.InstancedMesh(geometry, material, frame.cells.length);
    const transform = new THREE.Object3D();
    const color = new THREE.Color();
    const bounds = new THREE.Box3();
    frame.cells.forEach((cell, index) => {
      transform.position.fromArray(cell.position_um);
      transform.scale.setScalar(cell.diameter_um);
      transform.updateMatrix();
      mesh.setMatrixAt(index, transform.matrix);
      color.set(populationColor(cell.population));
      if (cell.arrested) color.lerp(new THREE.Color("#152f43"), 0.58);
      mesh.setColorAt(index, color);
      bounds.expandByPoint(transform.position);
    });
    mesh.instanceMatrix.needsUpdate = true;
    if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true;
    scene.add(mesh);
    if (!fitted.current) {
      const center = bounds.getCenter(new THREE.Vector3());
      const radius = Math.max(bounds.getSize(new THREE.Vector3()).length() / 2, 15);
      controls.target.copy(center);
      camera.position.copy(center).addScaledVector(new THREE.Vector3(1.1, 0.85, 1.5), radius);
      controls.update();
      fitted.current = true;
    }
    return () => {
      scene.remove(mesh);
      mesh.dispose();
    };
  }, [frame]);

  return (
    <div className="viewport">
      <div className="canvas-host" ref={mount} role="img" aria-label="3D view of cell positions" />
      {error && <p className="viewport-message">{error}</p>}
      {!error && !frame?.cells.length && (
        <p className="viewport-message">{frame ? "No cells at this step." : "Run a model or open a completed run."}</p>
      )}
    </div>
  );
}
