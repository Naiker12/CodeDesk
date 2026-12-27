// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

import { spawn } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const directory = resolve('docs/benchmarks/hardware');
await mkdir(directory, { recursive: true });
const results=[];
for (const source of ['pattern','monitor']) {
  for (const codec of ['h264','h264-hw']) {
    const report=resolve(directory,`${source}-${codec}.json`);
    const args=[...(source==='pattern'?['--test-pattern','--pattern-size','1920x1080','--verify-render']:['--monitor','1']), '--codec',codec,'--duration-seconds','5','--report',report];
    await new Promise((done,reject)=>{
      const child=spawn(resolve('target/debug/codedesk-viewer.exe'),args,{windowsHide:true,stdio:['ignore','ignore','pipe']});
      let error=''; child.stderr.on('data',data=>{error=(error+data.toString()).slice(-5000);});
      const timer=setTimeout(()=>{child.kill();reject(Error('Timeout de la prueba hardware'));},60000);
      child.on('error',e=>{clearTimeout(timer);reject(e);});
      child.on('exit',code=>{clearTimeout(timer);code===0?done():reject(Error(`Exit ${code}: ${error}`));});
    });
    const data=JSON.parse(await readFile(report,'utf8')); const run=data.pipeline_runs[0];
    if(data.error||!data.frames_submitted||!run?.encoded_packets)throw Error('No hubo video válido');
    if(codec==='h264-hw'){
      if(!run.encoder_backend.startsWith('Media Foundation hardware D3D11:'))throw Error(`No se verificó encoder hardware D3D11: ${run.encoder_backend}`);
      if(!run.decoder_backend.startsWith('Media Foundation DXVA D3D11:'))throw Error(`No se verificó decoder hardware DXVA: ${run.decoder_backend}`);
      if(!run.zero_copy_gpu||run.cpu_frame_copies!==0)throw Error('No se verificó ruta zero-copy GPU');
    }
    if(source==='pattern'&&!data.gpu_pattern_verified)throw Error('Verificación de color GPU fallida');
    const summary={source,codec,adapter:data.adapter,encoder:run.encoder_backend,decoder:run.decoder_backend,zero_copy_gpu:run.zero_copy_gpu,cpu_frame_copies:run.cpu_frame_copies,compressed_bytes:run.compressed_packet_bytes_copied,frames:data.frames_submitted,fps:data.frames_submitted/data.capture_active_seconds,
      mean_ms:data.mean_callback_to_submit_ms,p95_ms:data.callback_to_submit.p95_ms,readback_ms:run.readback.mean_ms,row_copy_ms:run.row_copy.mean_ms,encode_ms:run.encode.mean_ms,convert_ms:run.input_color_conversion.mean_ms,decode_ms:run.decode_and_pack.mean_ms,gpu_upload_ms:data.gpu_upload_cpu_time.mean_ms,gpu_upload_bytes:data.gpu_upload_bytes};
    results.push(summary); console.log(JSON.stringify(summary));
  }
}
await writeFile(resolve(directory,'summary.json'),JSON.stringify({note:'Sequential five-second local tests. h264-hw uses zero-copy D3D11 capture/VideoProcessor/MF hardware encode/MF DXVA decode/D3D11 render (only compressed H.264 packets cross CPU). Monitor workload uncontrolled. No pixels saved.',results},null,2));
