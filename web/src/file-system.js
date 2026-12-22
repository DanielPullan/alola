// The files that the engine sees: the site, a folder for the pages and one
// for the report, all in memory. It has no way to the computer's own files.

import { Directory, File, OpenDirectory, OpenFile } from '../vendor/browser_wasi_shim/fs_mem.js';
import {
  Dirent,
  ERRNO_BADF,
  ERRNO_EXIST,
  ERRNO_PERM,
  ERRNO_SUCCESS,
  FILETYPE_DIRECTORY,
  Filestat,
  Prestat,
} from '../vendor/browser_wasi_shim/wasi_defs.js';
import { Failure } from './failure.js';

/// What WASI tells about a file. The shim puts the three times in the wrong
/// places, so the last bytes of one are never written: they hold whatever was
/// there, and the engine takes it for a file that changes under its hands.
class Details extends Filestat {
  write_bytes(view, at) {
    super.write_bytes(view, at);
    view.setBigUint64(at + 32, this.size, true);
    for (const [offset, time] of [[40, this.atim], [48, this.mtim], [56, this.ctim]]) view.setBigUint64(at + offset, time, true);
  }
}

const detailsOf = ({ ino, filetype, size }) => new Details(ino, filetype, size);

/// A file that the engine can read but not change.
class SiteFile extends File {
  constructor(data) {
    super(new ArrayBuffer(0), { readonly: true });
    // Not through the constructor, which would copy it.
    this.data = data;
  }

  stat() {
    return detailsOf(super.stat());
  }
}

/// A file that the engine writes. The shim's own copies the whole file for
/// each piece added, which takes far too long for a large picture.
class MadeFile extends File {
  constructor() {
    super(new ArrayBuffer(0));
  }

  stat() {
    return detailsOf(super.stat());
  }

  path_open(oflags, rights, flags) {
    const opened = super.path_open(oflags, rights, flags);
    if (opened.fd_obj) {
      const file = new OpenMadeFile(this);
      file.file_pos = opened.fd_obj.file_pos;
      opened.fd_obj = file;
    }
    return opened;
  }
}

class OpenMadeFile extends OpenFile {
  fd_write(bytes) {
    const result = this.fd_pwrite(bytes, this.file_pos);
    this.file_pos += BigInt(result.nwritten);
    return result;
  }

  fd_pwrite(bytes, offset) {
    const { file } = this;
    const start = Number(offset);
    const end = start + bytes.length;
    if (end > file.data.length) {
      if (end > file.data.buffer.byteLength) {
        const larger = new Uint8Array(Math.max(end, file.data.length * 2));
        larger.set(file.data);
        file.data = larger;
      }
      file.data = new Uint8Array(file.data.buffer, 0, end);
    }
    file.data.set(bytes, start);
    return { ret: ERRNO_SUCCESS, nwritten: bytes.length };
  }
}

/// A folder that lists its files in a time that grows with their number, not
/// with its square, and makes the files above.
class Folder extends Directory {
  constructor(readonly) {
    super(new Map());
    this.readonly = readonly;
  }

  stat() {
    return detailsOf(super.stat());
  }

  path_open() {
    return { ret: ERRNO_SUCCESS, fd_obj: new OpenFolder(this) };
  }

  create_entry_for_path(path, isFolder) {
    const parts = path.split('/').filter((part) => part !== '' && part !== '.');
    const name = parts.pop();
    const { ret, entry: parent } = this.get_entry_for_path({ parts, is_dir: true });
    if (!parent) return { ret, entry: null };
    if (parent.readonly) return { ret: ERRNO_PERM, entry: null };
    if (parent.contents.has(name)) return { ret: ERRNO_EXIST, entry: null };
    const entry = isFolder ? new Folder(false) : new MadeFile();
    parent.add(name, entry);
    return { ret: ERRNO_SUCCESS, entry };
  }

  add(name, entry) {
    if (entry instanceof Directory) entry.parent = this;
    this.contents.set(name, entry);
  }
}

class OpenFolder extends OpenDirectory {
  fd_readdir_single(cookie) {
    if (cookie < 2n) {
      this.list = [...this.dir.contents];
      return super.fd_readdir_single(cookie);
    }
    this.list ??= [...this.dir.contents];
    const found = this.list[Number(cookie - 2n)];
    if (!found) return { ret: ERRNO_SUCCESS, dirent: null };
    const [name, entry] = found;
    return { ret: ERRNO_SUCCESS, dirent: new Dirent(cookie + 1n, entry.ino, name, entry.stat().filetype) };
  }
}

/// `/`, the one folder that is open when the engine starts.
class Top extends OpenFolder {
  fd_prestat_get() {
    return { ret: 0, prestat: Prestat.dir('/') };
  }

  fd_close() {
    return ERRNO_BADF;
  }
}

/// `/` with the site in `/site` and an empty `/out`. `files` is path → bytes.
export function makeFileSystem(files, folders = []) {
  const root = new Folder(false);
  const site = new Folder(true);
  root.add('site', site);
  root.add('out', new Folder(false));
  const folderAt = (parts, path) => {
    let folder = site;
    for (const part of parts) {
      let next = folder.contents.get(part);
      if (!next) folder.add(part, (next = new Folder(true)));
      if (!(next instanceof Directory)) throw clash(path);
      folder = next;
    }
    return folder;
  };
  for (const [path, data] of files) {
    const parts = path.split('/');
    const name = parts.pop();
    const folder = folderAt(parts, path);
    if (folder.contents.has(name)) throw clash(path);
    folder.add(name, new SiteFile(data));
  }
  for (const path of folders) folderAt(path.split('/'), path);
  return { root, top: new Top(root) };
}

/// Every file under a folder of the engine's, as path → bytes.
export function filesIn(folder, prefix = '', found = new Map()) {
  for (const [name, entry] of folder.contents) {
    if (entry.stat().filetype === FILETYPE_DIRECTORY) filesIn(entry, `${prefix}${name}/`, found);
    else found.set(prefix + name, entry.data);
  }
  return found;
}

const clash = (path) =>
  new Failure(
    'A file and a folder in there have the same name.',
    'Unpack the zip, look at the two, and drop the folder instead.',
    path,
  );
