// A failure that a visitor is told about: what went wrong, what to do next,
// and, if there are any, details in the program's own words.

export class Failure extends Error {
  constructor(what, next, details = '') {
    super(what);
    this.what = what;
    this.next = next;
    this.details = details;
  }
}
